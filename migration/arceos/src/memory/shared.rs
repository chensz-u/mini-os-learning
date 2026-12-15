//! A shared inode owns one weak page index. Only resident leaves pin frames.
//! Faults, fd I/O and writeback run with the single-hart process table locked.
use super::*;
use crate::storage::{FileMapping, MappedPages};
use core::sync::atomic::{AtomicBool, Ordering};
use kspin::SpinNoIrq;
use std::sync::Weak;

pub(crate) struct SharedFile {
    file: SpinNoIrq<FileMapping>,
    pages: SpinNoIrq<Vec<Weak<DataPage>>>,
}

// The index holds a Weak, which still owns the Arc allocation after the
// physical frame is gone. Retire it on the last leaf (or failed candidate)
// without keeping a deleted inode alive in a zombie process.
pub(super) struct FilePage {
    file: Weak<SharedFile>,
    index: usize,
    pub(super) dirty: AtomicBool,
}

impl Drop for FilePage {
    fn drop(&mut self) {
        if let Some(file) = self.file.upgrade() {
            let mut pages = file.pages.lock();
            if pages[self.index].strong_count() == 0 {
                pages[self.index] = Weak::new();
            }
        }
    }
}

impl SharedFile {
    pub(super) fn open(file: FileMapping) -> Result<Arc<Self>, isize> {
        if let Some(existing) = file.cache() {
            let erased: Arc<dyn core::any::Any + Send + Sync> = existing;
            let cache = erased.downcast::<Self>().map_err(|_| mini_abi::EIO)?;
            // A read-only mapping can precede the first write-capable opener.
            // Individual regions keep their own maximum permission.
            if file.writable() {
                *cache.file.lock() = file;
            }
            return Ok(cache);
        }
        let mut pages = Vec::new();
        let count = crate::storage::FILE_LIMIT / PAGE;
        pages
            .try_reserve_exact(count)
            .map_err(|_| mini_abi::ENOMEM)?;
        pages.resize_with(count, Weak::new);
        let cache = Arc::try_new(Self {
            file: SpinNoIrq::new(file.clone()),
            pages: SpinNoIrq::new(pages),
        })
        .map_err(|_| mini_abi::ENOMEM)?;
        let erased: Arc<dyn MappedPages> = cache.clone();
        file.attach(&erased);
        Ok(cache)
    }

    pub(super) fn page(self: &Arc<Self>, offset: usize) -> AxResult<Arc<DataPage>> {
        let index = offset / PAGE;
        if let Some(page) = self
            .pages
            .lock()
            .get(index)
            .ok_or(AxError::UnexpectedEof)?
            .upgrade()
        {
            return Ok(page);
        }
        let mut page = DataPage::allocate(None)?;
        let unique = Arc::get_mut(&mut page).expect("unpublished page");
        // The destination is new, zeroed and not yet indexed. The file read
        // can consult this index, so never hold its lock across VFS calls.
        let bytes = unsafe {
            core::slice::from_raw_parts_mut(phys_to_virt(unique.physical).as_mut_ptr(), PAGE)
        };
        if self
            .file
            .lock()
            .read_at(offset, bytes)
            .map_err(|_| AxError::Io)?
            == 0
        {
            return Err(AxError::UnexpectedEof);
        }
        unique.kind = PageKind::File(FilePage {
            file: Arc::downgrade(self),
            index,
            dirty: AtomicBool::new(false),
        });
        self.pages.lock()[index] = Arc::downgrade(&page);
        Ok(page)
    }

    pub(super) fn flush_page(&self, offset: usize) -> Result<(), isize> {
        let Some(page) = self.pages.lock()[offset / PAGE].upgrade() else {
            return Ok(());
        };
        let PageKind::File(metadata) = &page.kind else {
            unreachable!("indexed file page")
        };
        let dirty = &metadata.dirty;
        if dirty.load(Ordering::Relaxed) {
            // User execution is suspended on this hart. write_back never
            // calls the ordinary file-write notification for this buffer.
            let bytes =
                unsafe { core::slice::from_raw_parts(phys_to_virt(page.physical).as_ptr(), PAGE) };
            self.file.lock().write_back(offset, bytes)?;
            dirty.store(false, Ordering::Relaxed);
        }
        Ok(())
    }

    fn visit(&self, start: usize, end: usize, mut apply: impl FnMut(usize, usize, *mut u8)) {
        if end <= start {
            return;
        }
        for base in (start & !(PAGE - 1)..end).step_by(PAGE) {
            let Some(page) = self.pages.lock()[base / PAGE].upgrade() else {
                continue;
            };
            let from = start.max(base);
            let to = end.min(base + PAGE);
            apply(
                from,
                to,
                phys_to_virt(page.physical)
                    .as_mut_ptr()
                    .wrapping_add(from - base),
            );
        }
    }
}

impl Drop for SharedFile {
    fn drop(&mut self) {
        self.file.lock().detach_expired();
    }
}

impl MappedPages for SharedFile {
    fn writeback(&self) -> Result<(), isize> {
        for offset in (0..crate::storage::FILE_LIMIT).step_by(PAGE) {
            self.flush_page(offset)?;
        }
        Ok(())
    }

    fn overlay(&self, offset: usize, bytes: &mut [u8]) {
        // Read destinations are kernel staging buffers or unpublished pages.
        self.visit(offset, offset + bytes.len(), |a, b, page| unsafe {
            core::ptr::copy_nonoverlapping(page, bytes.as_mut_ptr().add(a - offset), b - a)
        });
    }

    fn update(&self, offset: usize, bytes: &[u8], old_size: usize) {
        // Descriptor writes are already copied into a kernel buffer. Never
        // resurrect user writes to EOF padding if a stale cursor leaves a hole.
        self.visit(old_size, offset, |a, b, page| unsafe {
            core::ptr::write_bytes(page, 0, b - a)
        });
        self.visit(offset, offset + bytes.len(), |a, b, page| unsafe {
            core::ptr::copy_nonoverlapping(bytes.as_ptr().add(a - offset), page, b - a)
        });
    }
}

impl UserMemory {
    /// A successful writeback can clean pages also mapped by other processes.
    /// Revoke every writable alias before any user task can run again.
    pub(crate) fn rearm_clean(&mut self) {
        for frame in &self.frames {
            if frame.page.clean_file()
                && self
                    .table
                    .query(frame.address.into())
                    .expect("owned leaf")
                    .1
                    .contains(MappingFlags::WRITE)
            {
                self.table
                    .protect(frame.address.into(), frame.flags - MappingFlags::WRITE)
                    .expect("resident shared leaf")
                    .1
                    .flush();
            }
        }
    }
}
