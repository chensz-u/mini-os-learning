//! Anonymous shared mappings have no file to reload from. A slot owns the
//! data even when every process has discarded its PTE. Only the last mapping
//! of that offset releases the data, independently of neighboring offsets.
use super::{Arc, AxResult, DataPage, PageKind, Vec};
use kspin::SpinNoIrq;
use mini_abi::ENOMEM;

struct Slot {
    mappings: usize,
    page: Option<Arc<DataPage>>,
}

pub(crate) struct AnonymousMemory(SpinNoIrq<Vec<Slot>>);

impl AnonymousMemory {
    pub(super) fn new(pages: usize) -> Result<Arc<Self>, isize> {
        let mut slots = Vec::new();
        slots.try_reserve_exact(pages).map_err(|_| ENOMEM)?;
        slots.resize_with(pages, || Slot {
            mappings: 1,
            page: None,
        });
        Arc::try_new(Self(SpinNoIrq::new(slots))).map_err(|_| ENOMEM)
    }

    pub(super) fn inherit(&self, range: core::ops::Range<usize>) {
        for slot in &mut self.0.lock()[range] {
            slot.mappings += 1;
        }
    }

    pub(super) fn release(&self, range: core::ops::Range<usize>) {
        for slot in &mut self.0.lock()[range] {
            debug_assert!(slot.mappings > 0);
            slot.mappings -= 1;
            if slot.mappings == 0 {
                slot.page = None;
            }
        }
    }

    /// The single-hart process table serializes a fault through commit. Keep
    /// newly allocated data private to the candidate until its last map succeeds.
    pub(super) fn prepare(&self, index: usize) -> AxResult<Arc<DataPage>> {
        if let Some(page) = &self.0.lock()[index].page {
            return Ok(page.clone());
        }
        let mut page = DataPage::allocate(None)?;
        Arc::get_mut(&mut page).expect("unpublished page").kind = PageKind::SharedAnon;
        Ok(page)
    }

    pub(super) fn publish(&self, index: usize, page: &Arc<DataPage>) {
        let mut slots = self.0.lock();
        let slot = &mut slots[index];
        debug_assert!(slot.mappings > 0);
        if let Some(existing) = &slot.page {
            debug_assert!(Arc::ptr_eq(existing, page));
        } else {
            slot.page = Some(page.clone());
        }
    }
}
