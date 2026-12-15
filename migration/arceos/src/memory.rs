//! Fallible ownership of user frames, using the ArceOS allocator and page tables.
use axerrno::{AxError, AxResult};
use axhal::{
    mem::{phys_to_virt, virt_to_phys},
    paging::{MappingFlags, PageSize, PageTable},
};
use memory_addr::{PhysAddr, VirtAddr};
use std::{sync::Arc, vec::Vec};

mod anonymous;
pub(crate) use anonymous::SharedWord;
mod demand;
mod heap;
#[cfg(feature = "allocation-audit")]
pub(crate) mod mapping_audit;
mod regions;
#[cfg(feature = "disk-shell")]
mod shared;
pub(crate) use regions::Backing;
mod stats;
pub use stats::live_frames;
pub(crate) fn memory_error(error: axerrno::AxError) -> isize {
    match error {
        axerrno::AxError::NoMemory => mini_abi::ENOMEM,
        axerrno::AxError::Io | axerrno::AxError::UnexpectedEof => mini_abi::EIO,
        _ => mini_abi::EFAULT,
    }
}

const PAGE: usize = 4096;
const USER_RW: MappingFlags = MappingFlags::USER
    .union(MappingFlags::READ)
    .union(MappingFlags::WRITE);
enum PageKind {
    Private,
    SharedAnon,
    #[cfg(feature = "disk-shell")]
    File(shared::FilePage),
}

struct DataPage {
    physical: PhysAddr,
    kind: PageKind,
}

impl DataPage {
    fn shared_mapping(&self) -> bool {
        !matches!(self.kind, PageKind::Private)
    }

    // A shared anonymous object's pin is not another resident user leaf.
    fn leaf_count(page: &Arc<Self>) -> usize {
        Arc::strong_count(page) - usize::from(matches!(page.kind, PageKind::SharedAnon))
    }

    fn clean_file(&self) -> bool {
        #[cfg(feature = "disk-shell")]
        if let PageKind::File(page) = &self.kind {
            return !page.dirty.load(core::sync::atomic::Ordering::Relaxed);
        }
        false
    }
    fn written(&self) {
        #[cfg(feature = "disk-shell")]
        if let PageKind::File(page) = &self.kind {
            page.dirty
                .store(true, core::sync::atomic::Ordering::Relaxed);
        }
    }
    fn allocate(source: Option<&Self>) -> AxResult<Arc<Self>> {
        let address = axalloc::global_allocator()
            .alloc_pages(1, 4096)
            .map_err(|_| AxError::NoMemory)?;
        stats::new_data();
        // Initialize every byte before publishing a mapping or sharing ownership.
        unsafe {
            if let Some(page) = source {
                core::ptr::copy_nonoverlapping(
                    phys_to_virt(page.physical).as_ptr(),
                    address as *mut u8,
                    4096,
                );
            } else {
                core::ptr::write_bytes(address as *mut u8, 0, 4096);
            }
        }
        Arc::try_new(Self {
            physical: virt_to_phys(address.into()),
            kind: PageKind::Private,
        })
        .map_err(|_| AxError::NoMemory)
    }
}
struct Frame {
    // Eligible to back another anonymous read. Never writable in hardware.
    zero: bool,
    page: Arc<DataPage>,
    address: usize,
    // Logical permissions survive temporary COW write protection.
    flags: MappingFlags,
}
impl Frame {
    fn effective_flags(&self) -> MappingFlags {
        if self.zero
            || self.page.clean_file()
            || (!self.page.shared_mapping() && Arc::strong_count(&self.page) > 1)
        {
            self.flags - MappingFlags::WRITE
        } else {
            self.flags
        }
    }
}

impl Drop for DataPage {
    fn drop(&mut self) {
        axalloc::global_allocator().dealloc_pages(phys_to_virt(self.physical).as_usize(), 1);
        stats::drop_data();
    }
}

pub struct UserMemory {
    // Drop the private page tables before releasing their data frames.
    table: PageTable,
    owned_tables: stats::OwnedTables,
    cow_copies: usize,
    lazy_allocations: usize,
    frames: Vec<Frame>,
    regions: Vec<regions::Region>,
    // One bit for each private 2 MiB Sv39 branch below USER_END.
    leaf_tables: u8,
    heap_base: usize,
    program_break: usize,
}

impl UserMemory {
    pub fn new(capacity: usize) -> AxResult<Self> {
        let mut frames = Vec::new();
        frames
            .try_reserve_exact(capacity)
            .map_err(|_| AxError::NoMemory)?;
        let mut table = PageTable::try_new().map_err(|_| AxError::NoMemory)?;
        let kernel = axmm::kernel_aspace().lock();
        table.copy_from(kernel.page_table(), kernel.base(), kernel.size());
        Ok(Self {
            table,
            owned_tables: stats::OwnedTables::root(),
            cow_copies: 0,
            lazy_allocations: 0,
            frames,
            regions: Vec::new(),
            leaf_tables: 0,
            heap_base: 0,
            program_break: 0,
        })
    }

    pub fn page_table(&self) -> &PageTable {
        &self.table
    }
    pub fn page_table_root(&self) -> PhysAddr {
        self.table.root_paddr()
    }

    pub fn map_zero(&mut self, start: usize, size: usize, flags: MappingFlags) -> AxResult {
        assert_eq!((start | size) & 4095, 0);
        assert!(self.frames.len() + size / 4096 <= self.frames.capacity());
        for address in (start..start + size).step_by(4096) {
            self.map_frame(
                Frame {
                    zero: false,
                    page: DataPage::allocate(None)?,
                    address,
                    flags,
                },
                flags,
            )?;
        }
        Ok(())
    }

    fn branch(address: usize) -> u8 {
        assert!(address < crate::userspace::USER_END);
        1 << (address >> 21)
    }

    // Used only while building an unpublished address space.
    fn map_frame(&mut self, frame: Frame, hardware: MappingFlags) -> AxResult {
        assert!(self.frames.len() < self.frames.capacity());
        let branch = Self::branch(frame.address);
        // The fixed Sv39 map operation allocates only intermediate page-table
        // frames. Sample unknown branches under the single-hart IRQ guard so a
        // partial installation on ENOMEM is counted until this candidate drops.
        let measurement = (self.leaf_tables & branch == 0).then(|| {
            let guard = kernel_guard::NoPreemptIrqSave::new();
            (guard, axalloc::global_allocator().used_pages())
        });
        let result = self.table.map(
            frame.address.into(),
            frame.page.physical,
            PageSize::Size4K,
            hardware,
        );
        if let Some((_guard, before)) = measurement {
            self.owned_tables
                .add(axalloc::global_allocator().used_pages() - before);
        }
        result.map_err(|_| AxError::NoMemory)?.ignore();
        self.leaf_tables |= branch;
        self.frames.push(frame);
        Ok(())
    }

    pub fn can_access(&self, start: usize, size: usize, flags: MappingFlags) -> bool {
        let Some(end) = start.checked_add(size) else {
            return false;
        };
        if size == 0 {
            return start <= crate::userspace::USER_END;
        }
        if start < 0x1000 || end > crate::userspace::USER_END {
            return false;
        }
        (start & !4095..end).step_by(4096).all(|address| {
            if self.heap_base != 0 && address >= self.heap_base && address < heap::LIMIT {
                if address < self.program_break {
                    end.min(address + 4096) <= self.program_break && USER_RW.contains(flags)
                } else {
                    self.region_flags(address)
                        .is_some_and(|rights| rights.contains(flags))
                }
            } else {
                self.frames
                    .iter()
                    .any(|frame| frame.address == address && frame.flags.contains(flags))
            }
        })
    }

    fn copy(&self, start: VirtAddr, bytes: *mut u8, size: usize, write: bool) -> AxResult {
        // Validate all pages before the first write, including cross-page status pointers.
        if !self.can_access(start.as_usize(), size, MappingFlags::USER) {
            return Err(AxError::BadAddress);
        }
        let mut done = 0;
        while done < size {
            let address = start.as_usize() + done;
            let count = (4096 - (address & 4095)).min(size - done);
            if !write && address < self.program_break && self.is_lazy(address) {
                unsafe { core::ptr::write_bytes(bytes.add(done), 0, count) };
                done += count;
                continue;
            }
            let (physical, _, _) = self
                .table
                .query(address.into())
                .map_err(|_| AxError::BadAddress)?;
            unsafe {
                let mapped = phys_to_virt(physical).as_mut_ptr();
                if write {
                    core::ptr::copy_nonoverlapping(bytes.add(done), mapped, count);
                } else {
                    core::ptr::copy_nonoverlapping(mapped, bytes.add(done), count);
                }
            }
            done += count;
        }
        Ok(())
    }

    pub fn read(&self, start: VirtAddr, bytes: &mut [u8]) -> AxResult {
        self.copy(start, bytes.as_mut_ptr(), bytes.len(), false)
    }

    pub fn write(&self, start: VirtAddr, bytes: &[u8]) -> AxResult {
        // Loader-only initialization may write RX pages, but never shared pages.
        let end = start
            .as_usize()
            .checked_add(bytes.len())
            .ok_or(AxError::BadAddress)?;
        for frame in &self.frames {
            if frame.address < end && frame.address + 4096 > start.as_usize() {
                assert!(!frame.zero, "initializing a zero alias");
                assert_eq!(
                    Arc::strong_count(&frame.page),
                    1,
                    "initializing shared data"
                );
            }
        }
        self.copy(start, bytes.as_ptr() as *mut u8, bytes.len(), true)
    }

    fn child_layout(&self) -> AxResult<Self> {
        let mut child = Self::new(self.frames.len())?;
        child.heap_base = self.heap_base;
        child.program_break = self.program_break;
        child
            .regions
            .try_reserve_exact(self.regions.len())
            .map_err(|_| AxError::NoMemory)?;
        child
            .regions
            .extend(self.regions.iter().map(regions::Region::inherit));
        Ok(child)
    }

    pub fn try_clone_eager(&self) -> AxResult<Self> {
        let mut child = self.child_layout()?;
        for frame in &self.frames {
            if frame.page.shared_mapping() {
                child.map_frame(
                    Frame {
                        zero: false,
                        page: Arc::clone(&frame.page),
                        address: frame.address,
                        flags: frame.flags,
                    },
                    frame.effective_flags(),
                )?;
                continue;
            }
            // Clone the backing frame, including a resident partial heap page.
            child.map_frame(
                Frame {
                    zero: false,
                    page: DataPage::allocate(Some(&frame.page))?,
                    address: frame.address,
                    flags: frame.flags,
                },
                frame.flags,
            )?;
            Self::copied_eager_page();
        }
        Ok(child)
    }

    /// Prepare an unpublished child. The caller commits parent protection only
    /// after all other fallible child-task preparation has succeeded.
    pub fn try_clone(&self) -> AxResult<Self> {
        let mut child = self.child_layout()?;
        for frame in &self.frames {
            child.map_frame(
                Frame {
                    zero: frame.zero,
                    page: Arc::clone(&frame.page),
                    address: frame.address,
                    flags: frame.flags,
                },
                if frame.page.shared_mapping() {
                    frame.effective_flags()
                } else {
                    frame.flags - MappingFlags::WRITE
                },
            )?;
        }
        Ok(child)
    }

    pub fn commit_cow(&mut self) {
        for frame in &self.frames {
            if !frame.page.shared_mapping() && frame.flags.contains(MappingFlags::WRITE) {
                self.table
                    .protect(frame.address.into(), frame.flags - MappingFlags::WRITE)
                    .expect("owned page must be mapped")
                    .1
                    .flush();
            }
        }
    }

    pub fn prepare_write(&mut self, start: usize, size: usize) -> AxResult<usize> {
        if !self.can_access(start, size, MappingFlags::USER | MappingFlags::WRITE) {
            return Err(AxError::BadAddress);
        }
        if size == 0 {
            return Ok(0);
        }
        let end = start + size;
        if (start & !4095..end)
            .step_by(4096)
            .any(|address| self.is_lazy(address))
        {
            return self.materialize(start, size, true);
        }
        let affected = |f: &Frame| f.address < end && f.address + 4096 > start;
        let count = self
            .frames
            .iter()
            .filter(|f| affected(f) && !f.page.shared_mapping() && Arc::strong_count(&f.page) > 1)
            .count();
        let mut prepared = Vec::new();
        let mut reused = 0;
        prepared
            .try_reserve_exact(count)
            .map_err(|_| AxError::NoMemory)?;
        for (index, frame) in self.frames.iter().enumerate().filter(|(_, f)| affected(f)) {
            if frame.page.shared_mapping() {
                continue;
            }
            if Arc::strong_count(&frame.page) > 1 {
                let page = DataPage::allocate(Some(&frame.page))?;
                prepared.push((index, page));
            } else if !self
                .table
                .query(frame.address.into())
                .expect("owned page")
                .1
                .contains(MappingFlags::WRITE)
            {
                reused += 1;
            }
        }
        // All allocation completed. These existing leaf updates do not allocate.
        for (index, page) in prepared {
            let frame = &mut self.frames[index];
            self.table
                .remap(frame.address.into(), page.physical, frame.flags)
                .expect("owned page must be mapped")
                .1
                .flush();
            frame.page = page;
        }
        for frame in self.frames.iter_mut().filter(|f| affected(f)) {
            // A unique final alias may be reused, but can no longer supply zeroes.
            frame.zero = false;
            frame.page.written();
            self.table
                .protect(frame.address.into(), frame.flags)
                .expect("owned page must be mapped")
                .1
                .flush();
        }
        self.committed_write(count, reused, 0);
        Ok(count)
    }

    pub fn write_user(&mut self, start: VirtAddr, bytes: &[u8]) -> AxResult {
        self.prepare_write(start.as_usize(), bytes.len())?;
        self.copy(start, bytes.as_ptr() as *mut u8, bytes.len(), true)
    }

    pub fn cow_fault(&mut self, address: usize, access: MappingFlags) -> AxResult<bool> {
        if self.is_lazy(address)
            && self.can_access(address, 1, access)
            && (access == (MappingFlags::USER | MappingFlags::READ)
                || access == (MappingFlags::USER | MappingFlags::WRITE))
        {
            self.materialize(address, 1, access.contains(MappingFlags::WRITE))?;
            return Ok(true);
        }
        if access != (MappingFlags::USER | MappingFlags::WRITE) {
            return Ok(false);
        }
        let Ok((_, actual, _)) = self.table.query(address.into()) else {
            return Ok(false);
        };
        if actual.contains(MappingFlags::WRITE)
            || !self.can_access(address, 1, MappingFlags::USER | MappingFlags::WRITE)
        {
            return Ok(false);
        }
        self.prepare_write(address, 1)?;
        Ok(true)
    }

    pub fn page_count(&self) -> usize {
        self.frames.len()
    }

    pub fn references(&self, address: usize) -> usize {
        Arc::strong_count(
            &self
                .frames
                .iter()
                .find(|f| f.address == address & !4095)
                .unwrap()
                .page,
        )
    }

    #[cfg(feature = "allocation-audit")]
    pub fn snapshot(&self) -> Vec<(usize, PhysAddr, MappingFlags, usize)> {
        self.frames
            .iter()
            .map(|frame| {
                let (physical, flags, _) = self.table.query(frame.address.into()).unwrap();
                (
                    frame.address,
                    physical,
                    flags,
                    Arc::strong_count(&frame.page),
                )
            })
            .collect()
    }

    #[cfg(feature = "allocation-audit")]
    pub fn matches_snapshot(&self, expected: &[(usize, PhysAddr, MappingFlags, usize)]) -> bool {
        self.frames.len() == expected.len()
            && self.frames.iter().zip(expected).all(|(frame, expected)| {
                let (physical, flags, _) = self.table.query(frame.address.into()).unwrap();
                (
                    frame.address,
                    physical,
                    flags,
                    Arc::strong_count(&frame.page),
                ) == *expected
            })
    }
}
