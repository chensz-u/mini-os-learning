//! Populate heap and mapped pages, committing all leaves together.
use super::*;

impl UserMemory {
    /// A syscall can be the first reader. Keep implicit zero reads for heap-only
    /// ranges, but fault in missing mapped pages before copying any bytes.
    pub(crate) fn prepare_read(&mut self, address: usize, length: usize) -> AxResult {
        if !self.can_access(address, length, MappingFlags::USER | MappingFlags::READ) {
            return Err(AxError::BadAddress);
        }
        if length != 0
            && (address & !(PAGE - 1)..address + length)
                .step_by(PAGE)
                .any(|va| self.region_flags(va).is_some() && self.is_lazy(va))
        {
            self.materialize(address, length, false)?;
        }
        Ok(())
    }

    pub(crate) fn read_user(&mut self, address: usize, bytes: &mut [u8]) -> AxResult {
        self.prepare_read(address, bytes.len())?;
        self.read(address.into(), bytes)
    }

    pub(super) fn is_lazy(&self, address: usize) -> bool {
        self.heap_base != 0
            && ((self.heap_base..self.program_break).contains(&address)
                || self.region_flags(address).is_some())
            && self.table.query(address.into()).is_err()
    }

    // The old root remains usable until every new intermediate table, data
    // page and ownership record exists. Dropping a candidate rolls them back.
    pub(super) fn materialize(
        &mut self,
        start: usize,
        size: usize,
        write: bool,
    ) -> AxResult<usize> {
        let end = start + size;
        let first = start & !4095;
        // Sv39 unmap clears the leaf and retains its intermediate tables.
        if end <= first + 4096 && self.leaf_tables & Self::branch(first) != 0 {
            debug_assert!(self.is_lazy(start));
            let frame = self.lazy_frame(first, write, &self.frames)?;
            self.frames.try_reserve(1).map_err(|_| AxError::NoMemory)?;
            self.table
                .map(
                    first.into(),
                    frame.page.physical,
                    PageSize::Size4K,
                    if write {
                        frame.flags
                    } else {
                        frame.effective_flags()
                    },
                )
                .expect("empty leaf in an existing user branch")
                .flush();
            if write {
                frame.page.written();
            }
            self.publish_anonymous(&frame);
            self.frames.push(frame);
            self.committed_write(0, 0, 1);
            return Ok(0);
        }
        let pages = (first..end).step_by(4096);
        let missing = pages.clone().filter(|&va| self.is_lazy(va)).count();
        let mut next = Self::new(self.frames.len() + missing)?;
        next.heap_base = self.heap_base;
        next.program_break = self.program_break;
        next.cow_copies = self.cow_copies;
        next.lazy_allocations = self.lazy_allocations;
        let mut copied = 0;
        let mut reused = 0;
        for frame in &self.frames {
            let va = frame.address;
            let writable = write && va < end && va + 4096 > start;
            let actual = self.table.query(va.into()).expect("owned user leaf").1;
            let flags = if writable { frame.flags } else { actual };
            let page = if writable
                && !frame.page.shared_mapping()
                && Arc::strong_count(&frame.page) > 1
            {
                let page = DataPage::allocate(Some(&frame.page))?;
                copied += 1;
                page
            } else {
                if writable && !frame.page.shared_mapping() && !actual.contains(MappingFlags::WRITE)
                {
                    reused += 1;
                }
                Arc::clone(&frame.page)
            };
            next.map_frame(
                Frame {
                    zero: frame.zero && !writable,
                    address: va,
                    flags: frame.flags,
                    page,
                },
                flags,
            )?;
        }
        for va in pages.filter(|&va| self.is_lazy(va)) {
            let frame = self.lazy_frame(va, write, &next.frames)?;
            let flags = if write {
                frame.flags
            } else {
                frame.effective_flags()
            };
            next.map_frame(frame, flags)?;
        }
        let _guard = kernel_guard::NoPreemptIrqSave::new();
        if axhal::asm::read_user_page_table() == self.page_table_root() {
            unsafe {
                axtask::replace_current_page_table(next.page_table_root());
            }
        }
        // A failed candidate must never mark an existing shared page dirty.
        if write {
            for frame in &next.frames {
                if (first..end).contains(&frame.address) {
                    frame.page.written();
                }
            }
        }
        // All fallible preparation has finished. Only the appended leaves
        // can establish new anonymous backing pages.
        for frame in &next.frames[self.frames.len()..] {
            self.publish_anonymous(frame);
        }
        next.regions = core::mem::take(&mut self.regions);
        core::mem::swap(self, &mut next);
        self.committed_write(copied, reused, missing);
        Ok(copied)
    }
}
