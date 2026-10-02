//! Sv39 with shared supervisor-only identity mappings; user buffers are translated explicitly.
use alloc::{
    alloc::{alloc_zeroed, dealloc, Layout},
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
#[global_allocator]
static HEAP: LockedHeap<32> = LockedHeap::empty();
#[repr(align(4096))]
struct HeapSpace([u8; 8 * 1024 * 1024]);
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
struct Frame {
    address: usize,
}
impl Frame {
    fn new() -> Result<Self, ()> {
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
        FRAMES.fetch_add(1, Ordering::Relaxed);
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
struct UserPage {
    va: usize,
    frame: Frame,
    flags: usize,
}
pub struct Memory {
    root: usize,
    tables: Vec<Frame>,
    pages: Vec<UserPage>,
}
unsafe fn table(addr: usize) -> &'static mut [usize; 512] {
    &mut *(addr as *mut [usize; 512])
}
impl Memory {
    pub fn new() -> Result<Self, ()> {
        let mut tables = Vec::new();
        tables.try_reserve(1).map_err(|_| ())?;
        let frame = Frame::new()?;
        let root = frame.address;
        let mut memory = Self {
            root,
            tables: {
                tables.push(frame);
                tables
            },
            pages: Vec::new(),
        };
        // One aligned 1-GiB supervisor leaf includes all configured RAM; no U bit.
        unsafe {
            table(root)[2] = ((0x80000000usize >> 12) << 10) | 1 | R | W | X | 64 | 128;
        }
        for address in (0x10000000..0x10009000).step_by(PAGE) {
            memory.map(address, address, R | W)?;
        }
        Ok(memory)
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
        let frame = Frame::new()?;
        self.map(va, frame.address, flags | U)?;
        self.pages.push(UserPage {
            va,
            frame,
            flags: flags | U,
        });
        Ok(())
    }
    pub fn from_elf(bytes: &[u8], args: &[&str]) -> Result<(Self, usize, usize, usize), ()> {
        let elf =
            learning_core::elf::ElfImage::parse(bytes, 0x10000, STACK_BOTTOM).map_err(|_| ())?;
        let mut mem = Self::new()?;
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
                mem.add_page(va, flags)?;
            }
            mem.copy_to_mapped(
                segment.virtual_addr,
                &bytes[segment.file_offset..segment.file_offset + segment.file_size],
            );
        }
        for va in (STACK_BOTTOM..USER_END).step_by(PAGE) {
            mem.add_page(va, R | W)?;
        }
        if args.len() > 16 {
            return Err(());
        }
        let mut sp = USER_END;
        let mut pointers = Vec::new();
        pointers.try_reserve_exact(args.len()).map_err(|_| ())?;
        for arg in args {
            if arg.len() > 255 {
                return Err(());
            }
            sp = sp.checked_sub(arg.len() + 1).ok_or(())?;
            mem.copy_to_mapped(sp, arg.as_bytes());
            pointers.push(sp);
        }
        sp &= !7;
        sp = sp.checked_sub((pointers.len() + 1) * 8).ok_or(())?;
        let argv = sp;
        for (i, pointer) in pointers.iter().enumerate() {
            mem.copy_to_mapped(argv + i * 8, &pointer.to_le_bytes());
        }
        mem.copy_to_mapped(argv + pointers.len() * 8, &0usize.to_le_bytes());
        sp &= !15;
        unsafe {
            asm!("fence.i");
        }
        Ok((mem, elf.entry(), sp, argv))
    }
    fn page(&self, va: usize) -> Option<&UserPage> {
        self.pages.iter().find(|p| p.va == va & !(PAGE - 1))
    }
    pub fn valid(&self, start: usize, len: usize, write: bool) -> bool {
        let Some(end) = start.checked_add(len) else {
            return false;
        };
        if end > USER_END {
            return false;
        }
        if len == 0 {
            return true;
        }
        let mut at = start;
        while at < end {
            let Some(page) = self.page(at) else {
                return false;
            };
            if page.flags & U == 0 || page.flags & if write { W } else { R } == 0 {
                return false;
            }
            at = core::cmp::min(end, (at & !(PAGE - 1)) + PAGE);
        }
        true
    }
    fn copy_to_mapped(&self, start: usize, bytes: &[u8]) {
        for (offset, byte) in bytes.iter().enumerate() {
            let at = start + offset;
            let page = self.page(at).unwrap();
            unsafe {
                ((page.frame.address + at % PAGE) as *mut u8).write(*byte);
            }
        }
    }
    pub fn copy_in(&self, start: usize, len: usize) -> Result<Vec<u8>, ()> {
        if !self.valid(start, len, false) {
            return Err(());
        }
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(len).map_err(|_| ())?;
        for at in start..start + len {
            let page = self.page(at).unwrap();
            bytes.push(unsafe { ((page.frame.address + at % PAGE) as *const u8).read() });
        }
        Ok(bytes)
    }
    pub fn copy_out(&self, start: usize, bytes: &[u8]) -> Result<(), ()> {
        if !self.valid(start, bytes.len(), true) {
            return Err(());
        }
        self.copy_to_mapped(start, bytes);
        Ok(())
    }
    pub fn clone_eager(&self) -> Result<Self, ()> {
        let mut child = Self::new()?;
        child
            .pages
            .try_reserve_exact(self.pages.len())
            .map_err(|_| ())?;
        for page in &self.pages {
            child.add_page(page.va, page.flags & !U)?;
            let dest = child.page(page.va).unwrap();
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
        Ok(child)
    }
    pub fn activate(&self) {
        unsafe {
            asm!("csrw satp, {}",in(reg)(8usize<<60)|(self.root>>12));
            asm!("sfence.vma");
        }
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
    drop(frames);
    assert_eq!(frame_count(), baseline);
    crate::println!("[mm] recovered frames={}", frame_count());
}
pub fn bare() {
    unsafe {
        asm!("csrw satp, zero", "sfence.vma");
    }
}
