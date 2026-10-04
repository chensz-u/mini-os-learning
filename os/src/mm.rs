//! Separate kernel/user Sv39 trees; physical user buffers are translated explicitly.
use alloc::{
    alloc::{alloc, alloc_zeroed, dealloc, Layout},
    vec::Vec,
};
use buddy_system_allocator::LockedHeap;
use core::arch::asm;
use core::sync::atomic::{AtomicUsize, Ordering};
pub const PAGE: usize = 4096;
pub const USER_END: usize = 0x800000;
pub const STACK_BOTTOM: usize = USER_END - 4 * PAGE;
const R: usize = 2;
const W: usize = 4;
const X: usize = 8;
const U: usize = 16;
const COW: usize = 1 << 8;
mod access;
pub mod kernel;
pub use access::AccessError;
static DATA_FRAMES: AtomicUsize = AtomicUsize::new(0);
static PEAK_FRAMES: AtomicUsize = AtomicUsize::new(0);
static COW_COPIES: AtomicUsize = AtomicUsize::new(0);
static COW_REUSES: AtomicUsize = AtomicUsize::new(0);
static LAZY_PAGES: AtomicUsize = AtomicUsize::new(0);
static EAGER_BYTES: AtomicUsize = AtomicUsize::new(0);
static LAST_FORK_DATA: AtomicUsize = AtomicUsize::new(0);
static LAST_FORK_TABLES: AtomicUsize = AtomicUsize::new(0);
static LAST_FORK_BYTES: AtomicUsize = AtomicUsize::new(0);
pub fn fork_snapshot() -> (usize, usize, usize) {
    let data = DATA_FRAMES.load(Ordering::Relaxed);
    (
        data,
        frame_count() - data,
        EAGER_BYTES.load(Ordering::Relaxed),
    )
}
pub fn fork_committed(before: (usize, usize, usize)) {
    let after = fork_snapshot();
    LAST_FORK_DATA.store(after.0 - before.0, Ordering::Relaxed);
    LAST_FORK_TABLES.store(after.1 - before.1, Ordering::Relaxed);
    LAST_FORK_BYTES.store(after.2 - before.2, Ordering::Relaxed);
}
#[global_allocator]
static HEAP: LockedHeap<32> = LockedHeap::empty();
#[repr(align(4096))]
struct HeapSpace([u8; 8 * 1024 * 1024]);
#[link_section = ".heap"]
static mut HEAP_SPACE: HeapSpace = HeapSpace([0; 8 * 1024 * 1024]);
static FRAMES: AtomicUsize = AtomicUsize::new(0);
pub fn init() {
    unsafe {
        HEAP.lock().init(
            core::ptr::addr_of_mut!(HEAP_SPACE.0) as usize,
            8 * 1024 * 1024,
        );
    }
}
pub fn frame_count() -> usize {
    FRAMES.load(Ordering::Relaxed)
}
pub fn memory_info() -> mini_abi::MemoryInfo {
    let heap = HEAP.lock();
    mini_abi::MemoryInfo {
        total: heap.stats_total_bytes(),
        used: heap.stats_alloc_actual(),
        frames: frame_count(),
        max_tasks: crate::task::MAX_TASKS,
    }
}
struct Frame {
    address: usize,
}
impl Frame {
    fn new() -> Result<Self, ()> {
        #[cfg(frame_audit)]
        if crate::frame_audit::frame() {
            return Err(());
        }
        #[cfg(test_hooks)]
        if crate::test_hooks::frame() {
            return Err(());
        }
        let heap = HEAP.lock();
        if heap
            .stats_total_bytes()
            .saturating_sub(heap.stats_alloc_actual())
            < 64 * 1024 + PAGE
        {
            return Err(());
        }
        drop(heap);
        let ptr = unsafe { alloc_zeroed(Layout::from_size_align(PAGE, PAGE).unwrap()) };
        if ptr.is_null() {
            return Err(());
        }
        let count = FRAMES.fetch_add(1, Ordering::Relaxed) + 1;
        PEAK_FRAMES.fetch_max(count, Ordering::Relaxed);
        Ok(Self {
            address: ptr as usize,
        })
    }
}
impl Drop for Frame {
    fn drop(&mut self) {
        unsafe {
            dealloc(
                self.address as *mut u8,
                Layout::from_size_align(PAGE, PAGE).unwrap(),
            );
        }
        FRAMES.fetch_sub(1, Ordering::Relaxed);
    }
}
// Single-hart reference count; metadata allocation is fallible and not a Frame failpoint.
struct SharedInner {
    refs: usize,
    frame: Frame,
}
struct SharedFrame(core::ptr::NonNull<SharedInner>);
impl SharedFrame {
    fn new() -> Result<Self, ()> {
        let frame = Frame::new()?;
        // Test-only null result takes the same rollback branch as real alloc failure.
        #[cfg(frame_audit)]
        let fail = crate::frame_audit::metadata();
        #[cfg(not(frame_audit))]
        let fail = false;
        let raw = if fail {
            core::ptr::null_mut()
        } else {
            unsafe { alloc(Layout::new::<SharedInner>()) as *mut SharedInner }
        };
        let Some(ptr) = core::ptr::NonNull::new(raw) else {
            return Err(());
        };
        unsafe {
            raw.write(SharedInner { refs: 1, frame });
        }
        DATA_FRAMES.fetch_add(1, Ordering::Relaxed);
        Ok(Self(ptr))
    }
    fn refs(&self) -> usize {
        unsafe { self.0.as_ref().refs }
    }
}
impl core::ops::Deref for SharedFrame {
    type Target = Frame;
    fn deref(&self) -> &Frame {
        unsafe { &self.0.as_ref().frame }
    }
}
impl Clone for SharedFrame {
    fn clone(&self) -> Self {
        unsafe {
            (*self.0.as_ptr()).refs += 1;
        }
        Self(self.0)
    }
}
impl Drop for SharedFrame {
    fn drop(&mut self) {
        unsafe {
            let raw = self.0.as_ptr();
            (*raw).refs -= 1;
            if (*raw).refs == 0 {
                core::ptr::drop_in_place(raw);
                dealloc(raw as *mut u8, Layout::new::<SharedInner>());
                DATA_FRAMES.fetch_sub(1, Ordering::Relaxed);
            }
        }
    }
}
struct UserPage {
    va: usize,
    frame: SharedFrame,
    flags: usize,
    cow: bool,
}
pub struct Memory {
    root: usize,
    tables: Vec<Frame>,
    pages: Vec<UserPage>,
    heap_base: usize,
    program_break: usize,
    heap_limit: usize,
    cow_copies: usize,
    lazy_pages: usize,
}
unsafe fn table(addr: usize) -> &'static mut [usize; 512] {
    &mut *(addr as *mut [usize; 512])
}
impl Memory {
    fn empty() -> Result<Self, ()> {
        let mut tables = Vec::new();
        tables.try_reserve(1).map_err(|_| ())?;
        let frame = Frame::new()?;
        let root = frame.address;
        let memory = Self {
            root,
            tables: {
                tables.push(frame);
                tables
            },
            pages: Vec::new(),
            heap_base: 0,
            program_break: 0,
            heap_limit: STACK_BOTTOM - PAGE,
            cow_copies: 0,
            lazy_pages: 0,
        };
        Ok(memory)
    }
    pub fn new() -> Result<Self, ()> {
        let mut mem = Self::empty()?;
        kernel::user_transition(&mut mem)?;
        Ok(mem)
    }
    fn map(&mut self, va: usize, pa: usize, flags: usize) -> Result<(), ()> {
        let mut address = self.root;
        for level in (1..=2).rev() {
            let index = (va >> (12 + 9 * level)) & 511;
            let entry = unsafe { table(address)[index] };
            if entry & 1 == 0 {
                self.tables.try_reserve(1).map_err(|_| ())?;
                let frame = Frame::new()?;
                unsafe {
                    table(address)[index] = (frame.address >> 12) << 10 | 1;
                }
                address = frame.address;
                self.tables.push(frame);
            } else {
                if entry & (R | W | X) != 0 {
                    return Err(());
                }
                address = (entry >> 10) << 12;
            }
        }
        let index = (va >> 12) & 511;
        unsafe {
            if table(address)[index] & 1 != 0 {
                return Err(());
            }
            table(address)[index] = (pa >> 12) << 10 | flags | 1 | 64 | 128;
        }
        Ok(())
    }
    fn add_page(&mut self, va: usize, flags: usize) -> Result<(), ()> {
        self.pages.try_reserve(1).map_err(|_| ())?;
        let frame = SharedFrame::new()?;
        self.map(va, frame.address, flags | U)?;
        self.pages.push(UserPage {
            va,
            frame,
            flags: flags | U,
            cow: false,
        });
        Ok(())
    }
    pub fn from_elf(bytes: &[u8], args: &[&str]) -> Result<(Self, usize, usize, usize), isize> {
        if args.len() > 16 || args.iter().any(|a| a.len() > 255) {
            return Err(mini_abi::EINVAL);
        }
        let elf = learning_core::elf::ElfImage::parse(bytes, 0x10000, STACK_BOTTOM)
            .map_err(|_| mini_abi::EINVAL)?;
        let mut mem = Self::new().map_err(|_| mini_abi::ENOMEM)?;
        for segment in elf.segments() {
            let flags = if segment.flags & 1 != 0 {
                R | X
            } else if segment.flags & 2 != 0 {
                R | W
            } else {
                R
            };
            for va in (segment.virtual_addr & !(PAGE - 1)
                ..(segment.virtual_addr + segment.memory_size + PAGE - 1) & !(PAGE - 1))
                .step_by(PAGE)
            {
                mem.add_page(va, flags).map_err(|_| mini_abi::ENOMEM)?;
            }
            mem.copy_to_mapped(
                segment.virtual_addr,
                &bytes[segment.file_offset..segment.file_offset + segment.file_size],
            );
        }
        let highest = elf.segments().try_fold(0usize, |top, s| {
            s.virtual_addr
                .checked_add(s.memory_size)
                .map(|end| top.max(end))
                .ok_or(mini_abi::EINVAL)
        })?;
        mem.heap_base = highest.checked_add(PAGE - 1).ok_or(mini_abi::EINVAL)? & !(PAGE - 1);
        if mem.heap_base > mem.heap_limit {
            return Err(mini_abi::EINVAL);
        }
        mem.program_break = mem.heap_base;
        for va in (STACK_BOTTOM..USER_END).step_by(PAGE) {
            mem.add_page(va, R | W).map_err(|_| mini_abi::ENOMEM)?;
        }
        let mut sp = USER_END;
        let mut pointers = [0usize; 16];
        for (i, arg) in args.iter().enumerate() {
            sp = sp.checked_sub(arg.len() + 1).ok_or(mini_abi::EINVAL)?;
            mem.copy_to_mapped(sp, arg.as_bytes());
            pointers[i] = sp;
        }
        sp &= !7;
        sp = sp
            .checked_sub((args.len() + 1) * 8)
            .ok_or(mini_abi::EINVAL)?;
        let argv = sp;
        for (i, pointer) in pointers[..args.len()].iter().enumerate() {
            mem.copy_to_mapped(argv + i * 8, &pointer.to_le_bytes());
        }
        mem.copy_to_mapped(argv + args.len() * 8, &0usize.to_le_bytes());
        sp &= !15;
        unsafe {
            asm!("fence.i");
        }
        mem.audit_user();
        Ok((mem, elf.entry(), sp, argv))
    }
    fn page(&self, va: usize) -> Option<&UserPage> {
        self.pages.iter().find(|p| p.va == va & !(PAGE - 1))
    }
    fn copy_to_mapped(&self, start: usize, bytes: &[u8]) {
        let mut offset = 0;
        while offset < bytes.len() {
            let at = start + offset;
            let page = self.page(at).unwrap();
            let count = core::cmp::min(PAGE - at % PAGE, bytes.len() - offset);
            unsafe {
                core::ptr::copy_nonoverlapping(
                    bytes.as_ptr().add(offset),
                    (page.frame.address + at % PAGE) as *mut u8,
                    count,
                );
            }
            offset += count;
        }
    }
    pub fn copy_in_into(&mut self, start: usize, bytes: &mut [u8]) -> Result<(), isize> {
        self.prepare(start, bytes.len(), false)
            .map_err(AccessError::errno)?;
        let mut offset = 0;
        while offset < bytes.len() {
            let at = start + offset;
            let page = self.page(at).unwrap();
            let count = core::cmp::min(PAGE - at % PAGE, bytes.len() - offset);
            unsafe {
                core::ptr::copy_nonoverlapping(
                    (page.frame.address + at % PAGE) as *const u8,
                    bytes.as_mut_ptr().add(offset),
                    count,
                );
            }
            offset += count;
        }
        Ok(())
    }
    pub fn copy_in(&mut self, start: usize, len: usize) -> Result<Vec<u8>, isize> {
        if !self.valid(start, len, false) {
            return Err(mini_abi::EFAULT);
        }
        let mut bytes = Vec::new();
        #[cfg(test_hooks)]
        if len != 0 && crate::test_hooks::buffer() {
            return Err(mini_abi::ENOMEM);
        }
        bytes.try_reserve_exact(len).map_err(|_| mini_abi::ENOMEM)?;
        bytes.resize(len, 0);
        self.copy_in_into(start, &mut bytes)?;
        Ok(bytes)
    }
    pub fn copy_out(&mut self, start: usize, bytes: &[u8]) -> Result<(), isize> {
        self.prepare(start, bytes.len(), true)
            .map_err(AccessError::errno)?;
        self.copy_to_mapped(start, bytes);
        Ok(())
    }
    pub fn clone_eager(&self) -> Result<Self, ()> {
        let mut child = Self::new()?;
        child.heap_base = self.heap_base;
        child.program_break = self.program_break;
        child.heap_limit = self.heap_limit;
        child
            .pages
            .try_reserve_exact(self.pages.len())
            .map_err(|_| ())?;
        for page in &self.pages {
            child.add_page(page.va, page.flags & !U)?;
            let dest = child.page(page.va).unwrap();
            EAGER_BYTES.fetch_add(PAGE, Ordering::Relaxed);
            unsafe {
                core::ptr::copy_nonoverlapping(
                    page.frame.address as *const u8,
                    dest.frame.address as *mut u8,
                    PAGE,
                );
            }
        }
        unsafe {
            asm!("fence.i");
        }
        child.audit_user();
        Ok(child)
    }
    pub fn activate(&self) {
        kernel::select(self);
    }
    pub fn map_data_page(&mut self, va: usize) -> Result<(), ()> {
        if va % PAGE != 0 || !(0x10000..STACK_BOTTOM).contains(&va) {
            return Err(());
        }
        self.add_page(va, R | W)
    }
}
pub fn self_test() {
    let baseline = frame_count();
    let first = Frame::new().unwrap();
    let address = first.address;
    drop(first);
    let reused = Frame::new().unwrap();
    assert_eq!(reused.address, address);
    drop(reused);
    let mut frames = Vec::new();
    frames.try_reserve_exact(2048).unwrap();
    while let Ok(frame) = Frame::new() {
        assert!(frames
            .iter()
            .all(|old: &Frame| old.address != frame.address));
        frames.push(frame);
    }
    crate::println!("[mm] exhausted frames={}", frames.len());
    assert!(matches!(
        Memory::from_elf(b"invalid", &[]),
        Err(mini_abi::EINVAL)
    ));
    assert!(matches!(
        Memory::from_elf(crate::task::APPS[0].1, &["isolate_a"]),
        Err(mini_abi::ENOMEM)
    ));
    crate::println!("[mm] loader invalid=-22 exhausted=-12");
    drop(frames);
    assert_eq!(frame_count(), baseline);
    crate::println!("[mm] recovered frames={}", frame_count());
}
pub fn bare() {
    assert!(
        !crate::task::paged(),
        "Bare is restricted to legacy nonpaged lessons"
    );
    unsafe {
        asm!("csrw satp, zero", "sfence.vma");
    }
}
