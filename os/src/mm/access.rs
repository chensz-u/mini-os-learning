//! All fallible user-buffer preparation happens before PTE/data publication.
use super::*;
#[derive(Debug, Clone, Copy)]
pub enum AccessError {
    Fault,
    LazyOom,
    CowOom,
    TableOom,
    MetadataOom,
}
impl AccessError {
    pub fn errno(self) -> isize {
        match self {
            Self::Fault => mini_abi::EFAULT,
            _ => mini_abi::ENOMEM,
        }
    }
}
struct Change {
    va: usize,
    frame: Option<SharedFrame>,
    lazy: bool,
}
impl Memory {
    #[cfg(frame_audit)]
    pub fn missing_tables(&self, va: usize) -> isize {
        if va >= USER_END {
            return mini_abi::EFAULT;
        }
        let mut address = self.root;
        for level in (1..=2).rev() {
            let entry = unsafe { table(address)[(va >> (12 + 9 * level)) & 511] };
            if entry & 1 == 0 {
                return level as isize;
            }
            if entry & (R | W | X) != 0 {
                return mini_abi::EFAULT;
            }
            address = (entry >> 10) << 12;
        }
        0
    }
    fn leaf(&self, va: usize) -> *mut usize {
        let mut address = self.root;
        for level in (1..=2).rev() {
            let entry = unsafe { table(address)[(va >> (12 + 9 * level)) & 511] };
            assert!(entry & 1 != 0 && entry & (R | W | X) == 0);
            address = (entry >> 10) << 12;
        }
        unsafe { table(address).as_mut_ptr().add((va >> 12) & 511) }
    }
    fn update(&self, page: &UserPage) {
        let flags = if page.cow {
            (page.flags & !W) | COW
        } else {
            page.flags
        };
        unsafe {
            self.leaf(page.va)
                .write((page.frame.address >> 12) << 10 | flags | 1 | 64 | 128);
        }
    }
    fn sync() {
        unsafe {
            asm!("sfence.vma");
        }
    }
    pub fn valid(&self, start: usize, len: usize, write: bool) -> bool {
        let Some(end) = start.checked_add(len) else {
            return false;
        };
        if end > USER_END {
            return false;
        }
        let mut at = start;
        while at < end {
            let next = core::cmp::min(end, (at & !(PAGE - 1)) + PAGE);
            if self.heap_base != 0 && at >= self.heap_base && at < STACK_BOTTOM {
                if next > self.program_break {
                    return false;
                }
            } else {
                let Some(p) = self.page(at) else {
                    return false;
                };
                if p.flags & U == 0 || p.flags & if write { W } else { R } == 0 {
                    return false;
                }
            }
            at = next;
        }
        true
    }
    pub fn prepare(&mut self, start: usize, len: usize, write: bool) -> Result<(), AccessError> {
        if !self.valid(start, len, write) {
            return Err(AccessError::Fault);
        }
        if len == 0 {
            return Ok(());
        }
        let end = start + len;
        let count = ((end - 1) / PAGE) - start / PAGE + 1;
        let needs = (start & !(PAGE - 1)..end)
            .step_by(PAGE)
            .any(|va| self.page(va).map_or(true, |p| write && p.cow));
        if !needs {
            return Ok(());
        }
        let mut changes = Vec::new();
        changes
            .try_reserve_exact(count)
            .map_err(|_| AccessError::MetadataOom)?;
        for va in (start & !(PAGE - 1)..end).step_by(PAGE) {
            match self.page(va) {
                None => changes.push(Change {
                    va,
                    frame: Some(SharedFrame::new().map_err(|_| AccessError::LazyOom)?),
                    lazy: true,
                }),
                Some(p) if write && p.cow => changes.push(Change {
                    va,
                    frame: if p.frame.refs() > 1 {
                        Some(SharedFrame::new().map_err(|_| AccessError::CowOom)?)
                    } else {
                        None
                    },
                    lazy: false,
                }),
                _ => {}
            }
        }
        let lazy = changes.iter().filter(|p| p.lazy).count();
        let mut pages = Vec::new();
        let mut tables = Vec::new();
        let mut extra = Vec::new();
        let mut undo: Vec<*mut usize> = Vec::new();
        if lazy != 0 {
            pages
                .try_reserve_exact(self.pages.len() + lazy)
                .map_err(|_| AccessError::MetadataOom)?;
            tables
                .try_reserve_exact(self.tables.len() + 2 * lazy)
                .map_err(|_| AccessError::MetadataOom)?;
            extra
                .try_reserve_exact(2 * lazy)
                .map_err(|_| AccessError::MetadataOom)?;
            undo.try_reserve_exact(2 * lazy)
                .map_err(|_| AccessError::MetadataOom)?;
            // Build missing table branches without publishing any user leaf.
            let result = (|| {
                for change in changes.iter().filter(|p| p.lazy) {
                    let mut address = self.root;
                    for level in (1..=2).rev() {
                        let entry = unsafe {
                            table(address)
                                .as_mut_ptr()
                                .add((change.va >> (12 + 9 * level)) & 511)
                        };
                        let value = unsafe { entry.read() };
                        if value & 1 == 0 {
                            let frame = Frame::new().map_err(|_| AccessError::TableOom)?;
                            unsafe {
                                entry.write((frame.address >> 12) << 10 | 1);
                            }
                            undo.push(entry);
                            #[cfg(frame_audit)]
                            crate::frame_audit::installed();
                            address = frame.address;
                            extra.push(frame);
                        } else {
                            if value & (R | W | X) != 0 {
                                return Err(AccessError::Fault);
                            }
                            address = (value >> 10) << 12;
                        }
                    }
                }
                Ok(())
            })();
            if let Err(error) = result {
                for entry in undo.into_iter().rev() {
                    unsafe {
                        entry.write(0);
                    }
                    #[cfg(frame_audit)]
                    crate::frame_audit::undone();
                }
                Self::sync();
                return Err(error);
            }
            // All allocations complete. Moving ownership into reserved vectors cannot fail.
            pages.extend(self.pages.drain(..));
            self.pages = pages;
            tables.extend(self.tables.drain(..));
            tables.extend(extra);
            self.tables = tables;
        }
        for change in changes {
            if change.lazy {
                let page = UserPage {
                    va: change.va,
                    frame: change.frame.unwrap(),
                    flags: U | R | W,
                    cow: false,
                };
                self.update(&page);
                self.pages.push(page);
                self.lazy_pages += 1;
                LAZY_PAGES.fetch_add(1, Ordering::Relaxed);
            } else {
                let index = self.pages.iter().position(|p| p.va == change.va).unwrap();
                if let Some(frame) = change.frame {
                    unsafe {
                        core::ptr::copy_nonoverlapping(
                            self.pages[index].frame.address as *const u8,
                            frame.address as *mut u8,
                            PAGE,
                        );
                    }
                    self.pages[index].frame = frame;
                    self.cow_copies += 1;
                    COW_COPIES.fetch_add(1, Ordering::Relaxed);
                } else {
                    COW_REUSES.fetch_add(1, Ordering::Relaxed);
                }
                self.pages[index].cow = false;
                self.update(&self.pages[index]);
            }
        }
        Self::sync();
        Ok(())
    }
    pub fn clone_cow(&mut self) -> Result<Self, ()> {
        let mut child = Self::new()?;
        child.heap_base = self.heap_base;
        child.program_break = self.program_break;
        child.heap_limit = self.heap_limit;
        child
            .pages
            .try_reserve_exact(self.pages.len())
            .map_err(|_| ())?;
        for page in &self.pages {
            let cow = page.flags & W != 0;
            child.map(
                page.va,
                page.frame.address,
                if cow {
                    (page.flags & !W) | COW
                } else {
                    page.flags
                },
            )?;
            child.pages.push(UserPage {
                va: page.va,
                frame: page.frame.clone(),
                flags: page.flags,
                cow,
            });
        }
        child.audit_user();
        // No fallible step after this point in address-space creation.
        for page in &mut self.pages {
            if page.flags & W != 0 {
                page.cow = true;
            }
        }
        for page in &self.pages {
            self.update(page);
        }
        Self::sync();
        Ok(child)
    }
    pub fn fault(&mut self, address: usize, write: bool) -> Result<(), AccessError> {
        if let Some(page) = self.page(address) {
            if !write || !page.cow || page.flags & W == 0 {
                return Err(AccessError::Fault);
            }
        }
        self.prepare(address, 1, write)
    }
    pub fn brk(&mut self, address: usize) -> isize {
        if address == 0 {
            return self.program_break as isize;
        }
        if address < self.heap_base || address > self.heap_limit {
            return mini_abi::EINVAL;
        }
        if address < self.program_break {
            let first = (address + PAGE - 1) & !(PAGE - 1);
            for page in self
                .pages
                .iter()
                .filter(|p| p.va >= first && p.va >= self.heap_base && p.va < self.heap_limit)
            {
                unsafe {
                    self.leaf(page.va).write(0);
                }
            }
            self.pages
                .retain(|p| !(p.va >= first && p.va >= self.heap_base && p.va < self.heap_limit));
            Self::sync();
        }
        self.program_break = address;
        address as isize
    }
    pub fn vm_info(&self) -> mini_abi::VmInfo {
        let frames = frame_count();
        let data = DATA_FRAMES.load(Ordering::Relaxed);
        mini_abi::VmInfo {
            version: 1,
            global_frames: frames,
            global_data_frames: data,
            global_table_frames: frames - data,
            resident_pages: self.pages.len(),
            heap_base: self.heap_base,
            brk: self.program_break,
            heap_limit: self.heap_limit,
            heap_reserved_pages: (self.program_break - self.heap_base + PAGE - 1) / PAGE,
            heap_resident_pages: self
                .pages
                .iter()
                .filter(|p| p.va >= self.heap_base && p.va < self.program_break)
                .count(),
            shared_pages: self.pages.iter().filter(|p| p.frame.refs() > 1).count(),
            cow_pages: self.pages.iter().filter(|p| p.cow).count(),
            cow_copies: COW_COPIES.load(Ordering::Relaxed),
            cow_reuses: COW_REUSES.load(Ordering::Relaxed),
            lazy_allocations: LAZY_PAGES.load(Ordering::Relaxed),
            eager_bytes: EAGER_BYTES.load(Ordering::Relaxed),
            last_fork_data: LAST_FORK_DATA.load(Ordering::Relaxed),
            last_fork_tables: LAST_FORK_TABLES.load(Ordering::Relaxed),
            last_fork_bytes: LAST_FORK_BYTES.load(Ordering::Relaxed),
            peak_frames: PEAK_FRAMES.load(Ordering::Relaxed),
            fork_mode: crate::FORK_EAGER as usize,
            process_cow_copies: self.cow_copies,
            process_lazy: self.lazy_pages,
        }
    }
}
