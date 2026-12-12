use super::*;

pub(super) const LIMIT: usize = crate::userspace::STACK_BOTTOM - 4096;

impl UserMemory {
    pub fn init_heap(&mut self, base: usize) -> AxResult {
        if base == 0 || base > LIMIT || base & 4095 != 0 {
            return Err(AxError::InvalidInput);
        }
        self.heap_base = base;
        self.program_break = base;
        Ok(())
    }

    pub fn brk(&mut self, address: usize) -> isize {
        if address == 0 {
            return self.program_break as isize;
        }
        if self.heap_base == 0 || !(self.heap_base..=LIMIT).contains(&address) {
            return mini_abi::EINVAL;
        }
        if address < self.program_break {
            let first = (address + 4095) & !4095;
            self.frames.retain(|frame| {
                if (first..self.program_break).contains(&frame.address) {
                    self.table
                        .unmap(frame.address.into())
                        .expect("owned heap leaf")
                        .2
                        .flush();
                    false
                } else {
                    true
                }
            });
        }
        self.program_break = address;
        address as isize
    }

    pub(super) fn is_lazy(&self, address: usize) -> bool {
        self.heap_base != 0
            && (self.heap_base..self.program_break).contains(&address)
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
            let page = DataPage::allocate(None)?;
            self.frames.try_reserve(1).map_err(|_| AxError::NoMemory)?;
            self.table
                .map(first.into(), page.physical, PageSize::Size4K, HEAP_FLAGS)
                .expect("empty leaf in an existing user branch")
                .flush();
            self.frames.push(Frame {
                address: first,
                flags: HEAP_FLAGS,
                page,
            });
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
            let page = if writable && Arc::strong_count(&frame.page) > 1 {
                let page = DataPage::allocate(Some(&frame.page))?;
                copied += 1;
                page
            } else {
                if writable && !actual.contains(MappingFlags::WRITE) {
                    reused += 1;
                }
                Arc::clone(&frame.page)
            };
            next.map_frame(
                Frame {
                    address: va,
                    flags: frame.flags,
                    page,
                },
                flags,
            )?;
        }
        for va in pages.filter(|&va| self.is_lazy(va)) {
            next.map_zero(va, 4096, HEAP_FLAGS)?;
        }
        let _guard = kernel_guard::NoPreemptIrqSave::new();
        if axhal::asm::read_user_page_table() == self.page_table_root() {
            unsafe {
                axtask::replace_current_page_table(next.page_table_root());
            }
        }
        core::mem::swap(self, &mut next);
        self.committed_write(copied, reused, missing);
        Ok(copied)
    }
}
