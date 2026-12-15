//! Mappings grow down below the stack guard. The heap grows up.
use super::anonymous::AnonymousMemory;
use super::*;
use mini_abi::{EINVAL, ENOMEM};

#[derive(Clone)]
pub(crate) enum Backing {
    Anonymous,
    SharedAnon(Arc<AnonymousMemory>),
    #[cfg(feature = "disk-shell")]
    File(crate::storage::FileMapping),
    #[cfg(feature = "disk-shell")]
    Shared {
        cache: Arc<shared::SharedFile>,
        can_write: bool,
    },
}

pub(crate) struct Region {
    start: usize,
    end: usize,
    flags: MappingFlags,
    offset: usize,
    backing: Backing,
}

impl Backing {
    #[cfg(feature = "disk-shell")]
    pub(crate) fn shared(file: crate::storage::FileMapping, write: bool) -> Result<Self, isize> {
        let can_write = file.writable();
        if write && !can_write {
            return Err(mini_abi::EACCES);
        }
        Ok(Self::Shared {
            cache: shared::SharedFile::open(file)?,
            can_write,
        })
    }
}
impl Drop for Region {
    fn drop(&mut self) {
        if let Backing::SharedAnon(memory) = &self.backing {
            memory.release(self.pages());
        }
    }
}

impl Region {
    fn pages(&self) -> core::ops::Range<usize> {
        let first = self.offset / PAGE;
        first..first + (self.end - self.start) / PAGE
    }

    // Fork adds one mapping per covered page, including pages never touched.
    // Splitting a region, in contrast, just transfers part of its coverage.
    pub(super) fn inherit(&self) -> Self {
        if let Backing::SharedAnon(memory) = &self.backing {
            memory.inherit(self.pages());
        }
        Self {
            backing: self.backing.clone(),
            ..*self
        }
    }

    fn split_off(&mut self, start: usize) -> Self {
        debug_assert!(self.start < start && start < self.end);
        let right = Self {
            start,
            end: self.end,
            flags: self.flags,
            offset: self.offset + (start - self.start),
            backing: self.backing.clone(),
        };
        self.end = start;
        right
    }

    fn contiguous(&self, next: &Self) -> bool {
        match (&self.backing, &next.backing) {
            (Backing::Anonymous, Backing::Anonymous) => true,
            (Backing::SharedAnon(left), Backing::SharedAnon(right)) => {
                Arc::ptr_eq(left, right) && self.offset + (self.end - self.start) == next.offset
            }
            #[cfg(feature = "disk-shell")]
            (Backing::File(left), Backing::File(right)) => {
                left.same_file(right) && self.offset + (self.end - self.start) == next.offset
            }
            #[cfg(feature = "disk-shell")]
            (
                Backing::Shared {
                    cache: left,
                    can_write: l,
                },
                Backing::Shared {
                    cache: right,
                    can_write: r,
                },
            ) => {
                l == r
                    && Arc::ptr_eq(left, right)
                    && self.offset + (self.end - self.start) == next.offset
            }
            _ => false,
        }
    }
}

fn data_flags(writable: bool) -> MappingFlags {
    if writable {
        USER_RW
    } else {
        USER_RW - MappingFlags::WRITE
    }
}

impl UserMemory {
    pub(super) fn heap_limit(&self) -> usize {
        self.regions.first().map_or(heap::LIMIT, |area| area.start)
    }

    pub(super) fn region_flags(&self, va: usize) -> Option<MappingFlags> {
        self.region(va).map(|r| r.flags)
    }

    fn region(&self, va: usize) -> Option<&Region> {
        let i = self.regions.partition_point(|r| r.end <= va);
        self.regions.get(i).filter(|r| r.start <= va)
    }

    pub(crate) fn shared_word(&self, address: usize) -> Result<SharedWord, isize> {
        if address % 4 != 0 {
            return Err(EINVAL);
        }
        let region = self.region(address).ok_or(mini_abi::EFAULT)?;
        let Backing::SharedAnon(memory) = &region.backing else {
            return Err(EINVAL);
        };
        Ok(SharedWord {
            memory: memory.clone(),
            offset: region.offset + (address - region.start),
        })
    }

    pub(crate) fn map_region(
        &mut self,
        length: usize,
        writable: bool,
        backing: Backing,
        offset: usize,
    ) -> Result<usize, isize> {
        self.map_with(length, writable, offset, |_| Ok(backing))
    }

    pub(crate) fn map_shared_anon(
        &mut self,
        length: usize,
        writable: bool,
    ) -> Result<usize, isize> {
        self.map_with(length, writable, 0, |pages| {
            AnonymousMemory::new(pages).map(Backing::SharedAnon)
        })
    }

    fn map_with(
        &mut self,
        length: usize,
        writable: bool,
        offset: usize,
        prepare: impl FnOnce(usize) -> Result<Backing, isize>,
    ) -> Result<usize, isize> {
        let size = round_length(length)?;
        if offset % PAGE != 0 || offset.checked_add(size).is_none() || self.heap_base == 0 {
            return Err(EINVAL);
        }
        // Highest fitting hole. A partially used heap page belongs to brk.
        let mut top = heap::LIMIT;
        let mut index = self.regions.len();
        for r in self.regions.iter().rev() {
            if top - r.end >= size {
                break;
            }
            top = r.start;
            index -= 1;
        }
        let start = top
            .checked_sub(size)
            .filter(|&a| a >= self.program_break)
            .ok_or(ENOMEM)?;
        let flags = data_flags(writable);
        let backing = prepare(size / PAGE)?;
        self.regions.try_reserve(1).map_err(|_| ENOMEM)?;
        self.regions.insert(
            index,
            Region {
                start,
                end: top,
                flags,
                offset,
                backing,
            },
        );
        Ok(start)
    }

    fn range_end(&self, start: usize, length: usize) -> Result<usize, isize> {
        let end = start.checked_add(round_length(length)?).ok_or(EINVAL)?;
        if start % PAGE != 0
            || start < self.program_break
            || end > heap::LIMIT
            || self.heap_base == 0
        {
            return Err(EINVAL);
        }
        Ok(end)
    }

    /// Validate the complete interval before changing any PTE or output.
    fn mapped_end(&self, start: usize, length: usize) -> Result<usize, isize> {
        let end = self.range_end(start, length)?;
        let mut cursor = start;
        while cursor < end {
            cursor = self.region(cursor).ok_or(ENOMEM)?.end;
        }
        Ok(end)
    }

    #[cfg(feature = "disk-shell")]
    fn flush_range(&self, start: usize, end: usize) -> Result<(), isize> {
        self.visit_shared(start, end, |cache, offset| cache.flush_page(offset))
    }

    #[cfg(feature = "disk-shell")]
    fn visit_shared(
        &self,
        start: usize,
        end: usize,
        mut visit: impl FnMut(&shared::SharedFile, usize) -> Result<(), isize>,
    ) -> Result<(), isize> {
        for r in self
            .regions
            .iter()
            .filter(|r| r.start < end && start < r.end)
        {
            if let Backing::Shared { cache, .. } = &r.backing {
                let offset = r.offset + (start.max(r.start) - r.start);
                let limit = r.offset + (end.min(r.end) - r.start);
                for page in (offset..limit.min(crate::storage::FILE_LIMIT)).step_by(PAGE) {
                    visit(cache, page)?;
                }
            }
        }
        Ok(())
    }

    #[cfg(feature = "disk-shell")]
    pub(crate) fn flush_mappings(&self) -> Result<(), isize> {
        self.flush_range(0, heap::LIMIT)
    }

    /// Exit cannot keep the old address space available for a retry. Record
    /// the first error and still give later pages and files a chance to drain.
    #[cfg(feature = "disk-shell")]
    pub(crate) fn flush_on_exit(&self) -> Result<(), isize> {
        let mut first_error = None;
        self.visit_shared(0, heap::LIMIT, |cache, offset| {
            if let Err(error) = cache.flush_page(offset) {
                first_error.get_or_insert(error);
            }
            Ok(())
        })?;
        first_error.map_or(Ok(()), Err)
    }

    #[cfg(feature = "disk-shell")]
    pub(crate) fn sync_mapped(&self, start: usize, length: usize) -> Result<(), isize> {
        let end = self.mapped_end(start, length)?;
        if self
            .regions
            .iter()
            .any(|r| r.start < end && start < r.end && !matches!(r.backing, Backing::Shared { .. }))
        {
            return Err(EINVAL);
        }
        self.flush_range(start, end)?;
        crate::disk::sync()
    }

    pub(crate) fn discard(&mut self, start: usize, length: usize) -> Result<(), isize> {
        let end = self.mapped_end(start, length)?;
        #[cfg(feature = "disk-shell")]
        self.flush_range(start, end)?;
        self.remove_leaves(start, end);
        Ok(())
    }

    pub(crate) fn mincore(
        &mut self,
        start: usize,
        length: usize,
        dest: usize,
    ) -> Result<(), isize> {
        let end = self.mapped_end(start, length)?;
        let count = (end - start) / PAGE;
        // Bounded by the 8 MiB user layout. The output itself can fault in pages,
        // so snapshot every leaf before starting the transactional copyout.
        let mut snapshot = [0u8; crate::userspace::USER_END / PAGE];
        for (out, va) in snapshot.iter_mut().zip((start..end).step_by(PAGE)) {
            *out = u8::from(self.table.query(va.into()).is_ok());
        }
        self.write_user(dest.into(), &snapshot[..count])
            .map_err(memory_error)
    }

    /// Respect file access rights, dirty tracking and private copy-on-write.
    pub(crate) fn protect(
        &mut self,
        start: usize,
        length: usize,
        writable: bool,
    ) -> Result<(), isize> {
        let end = self.mapped_end(start, length)?;
        #[cfg(feature = "disk-shell")]
        if writable
            && self.regions.iter().any(|r| {
                r.start < end
                    && start < r.end
                    && matches!(
                        r.backing,
                        Backing::Shared {
                            can_write: false,
                            ..
                        }
                    )
            })
        {
            return Err(mini_abi::EACCES);
        }
        let flags = data_flags(writable);
        let splits = [start, end]
            .into_iter()
            .filter(|&boundary| {
                self.region(boundary)
                    .is_some_and(|r| r.start < boundary && r.flags != flags)
            })
            .count();
        self.regions.try_reserve(splits).map_err(|_| ENOMEM)?;
        for boundary in [start, end] {
            let i = self.regions.partition_point(|r| r.end <= boundary);
            if let Some(r) = self.regions.get_mut(i) {
                if r.start < boundary && r.flags != flags {
                    let right = r.split_off(boundary);
                    self.regions.insert(i + 1, right);
                }
            }
        }
        for r in &mut self.regions {
            if r.start >= start && r.end <= end {
                r.flags = flags;
            }
        }
        self.regions.dedup_by(|right, left| {
            if left.end == right.start && left.flags == right.flags && left.contiguous(right) {
                left.end = right.end;
                // The surviving region now covers both spans. Drop no offsets.
                right.start = right.end;
                true
            } else {
                false
            }
        });
        for frame in &mut self.frames {
            if (start..end).contains(&frame.address) {
                frame.flags = flags;
                let hardware = frame.effective_flags();
                self.table
                    .protect(frame.address.into(), hardware)
                    .expect("resident mapped page")
                    .1
                    .flush();
            }
        }
        Ok(())
    }

    pub(crate) fn unmap(&mut self, start: usize, length: usize) -> Result<(), isize> {
        let end = self.range_end(start, length)?;
        // At most one region can straddle both ends. Reserve before touching
        // leaves or file pins, so a failed split preserves the old mapping.
        if self
            .region(start)
            .is_some_and(|r| r.start < start && end < r.end)
        {
            self.regions.try_reserve(1).map_err(|_| ENOMEM)?;
        }
        #[cfg(feature = "disk-shell")]
        self.flush_range(start, end)?;
        self.remove_leaves(start, end);
        for i in (0..self.regions.len()).rev() {
            let r = &mut self.regions[i];
            if r.end <= start {
                break;
            }
            if end <= r.start {
                continue;
            }
            if r.start < start {
                let mut removed = r.split_off(start);
                if end < removed.end {
                    let right = removed.split_off(end);
                    self.regions.insert(i + 1, right);
                }
            } else if end < r.end {
                *r = r.split_off(end);
            } else {
                self.regions.remove(i);
            }
        }
        Ok(())
    }

    pub(super) fn remove_leaves(&mut self, start: usize, end: usize) {
        self.frames.retain(|frame| {
            if !(start..end).contains(&frame.address) {
                return true;
            }
            self.table
                .unmap(frame.address.into())
                .expect("owned user leaf")
                .2
                .flush();
            false
        });
    }

    pub(super) fn publish_anonymous(&self, frame: &Frame) {
        if matches!(frame.page.kind, PageKind::SharedAnon) {
            let r = self.region(frame.address).expect("owned shared range");
            let Backing::SharedAnon(memory) = &r.backing else {
                unreachable!("anonymous page without backing object")
            };
            memory.publish((r.offset + frame.address - r.start) / PAGE, &frame.page);
        }
    }

    pub(super) fn lazy_frame(
        &self,
        address: usize,
        write: bool,
        resident: &[Frame],
    ) -> AxResult<Frame> {
        let region = self.region(address);
        if let Some(r) = region {
            let offset = r.offset + (address - r.start);
            let page = match &r.backing {
                Backing::SharedAnon(memory) => Some(memory.prepare(offset / PAGE)?),
                #[cfg(feature = "disk-shell")]
                Backing::Shared { cache, .. } => Some(cache.page(offset)?),
                _ => None,
            };
            if let Some(page) = page {
                return Ok(Frame {
                    zero: false,
                    page,
                    address,
                    flags: r.flags,
                });
            }
        }
        // Search only this address space (or the unpublished candidate). No
        // global pin survives the last unmap, exit, or failed page preparation.
        let zero = !write && region.is_some_and(|r| matches!(r.backing, Backing::Anonymous));
        let shared = if zero {
            resident.iter().find(|f| f.zero)
        } else {
            None
        };
        let page = match shared {
            Some(other) => Arc::clone(&other.page),
            None => DataPage::allocate(None)?,
        };
        let flags = if let Some(r) = region {
            match &r.backing {
                Backing::Anonymous => {}
                Backing::SharedAnon(_) => unreachable!(),
                #[cfg(feature = "disk-shell")]
                Backing::Shared { .. } => unreachable!(),
                #[cfg(feature = "disk-shell")]
                Backing::File(file) => {
                    // This zeroed frame is private and not yet in any page table.
                    let bytes = unsafe {
                        core::slice::from_raw_parts_mut(
                            phys_to_virt(page.physical).as_mut_ptr(),
                            PAGE,
                        )
                    };
                    let offset = r.offset + (address - r.start);
                    let n = file.read_at(offset, bytes).map_err(|_| AxError::Io)?;
                    if n == 0 {
                        return Err(AxError::UnexpectedEof);
                    }
                }
            }
            r.flags
        } else {
            debug_assert!((self.heap_base..self.program_break).contains(&address));
            USER_RW
        };
        Ok(Frame {
            zero,
            page,
            address,
            flags,
        })
    }
}

fn round_length(length: usize) -> Result<usize, isize> {
    length
        .checked_add(PAGE - 1)
        .map(|n| n & !(PAGE - 1))
        .filter(|&n| n != 0)
        .ok_or(EINVAL)
}
