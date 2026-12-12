//! Anonymous shared mappings have no file to reload from. A slot owns the
//! data even when every process has discarded its PTE. Only the last mapping
//! of that offset releases the data, independently of neighboring offsets.
use super::{Arc, AxResult, DataPage, PAGE, PageKind, Vec, phys_to_virt};
use core::sync::atomic::{AtomicU32, Ordering};
use kspin::SpinNoIrq;
use mini_abi::ENOMEM;

struct Slot {
    mappings: usize,
    page: Option<Arc<DataPage>>,
}

pub(crate) struct AnonymousMemory {
    slots: SpinNoIrq<Vec<Slot>>,
    queue: axtask::WaitQueue,
}

#[derive(Clone)]
pub(crate) struct SharedWord {
    pub(super) memory: Arc<AnonymousMemory>,
    pub(super) offset: usize,
}

impl SharedWord {
    pub(crate) fn matches(&self, other: &Self) -> bool {
        self.offset == other.offset && Arc::ptr_eq(&self.memory, &other.memory)
    }

    pub(crate) fn load(&self) -> u32 {
        let slots = self.memory.slots.lock();
        let Some(page) = &slots[self.offset / PAGE].page else {
            return 0; // A cold anonymous page is zero without materializing it.
        };
        // SAFETY: shared_word checks alignment. The complete word lies within
        // this pinned page and the direct kernel mapping is readable/writable.
        let address = phys_to_virt(page.physical).as_usize() + self.offset % PAGE;
        unsafe { AtomicU32::from_ptr(address as *mut u32) }.load(Ordering::Acquire)
    }

    pub(crate) fn has_peer(&self) -> bool {
        self.memory.slots.lock()[self.offset / PAGE].mappings > 1
    }

    pub(crate) fn queue(&self) -> &axtask::WaitQueue {
        &self.memory.queue
    }
}

impl AnonymousMemory {
    pub(super) fn new(pages: usize) -> Result<Arc<Self>, isize> {
        let mut slots = Vec::new();
        slots.try_reserve_exact(pages).map_err(|_| ENOMEM)?;
        slots.resize_with(pages, || Slot {
            mappings: 1,
            page: None,
        });
        Arc::try_new(Self {
            slots: SpinNoIrq::new(slots),
            queue: axtask::WaitQueue::new(),
        })
        .map_err(|_| ENOMEM)
    }

    pub(super) fn inherit(&self, range: core::ops::Range<usize>) {
        for slot in &mut self.slots.lock()[range] {
            slot.mappings += 1;
        }
    }

    pub(super) fn release(&self, range: core::ops::Range<usize>) {
        let mut detached = false;
        for slot in &mut self.slots.lock()[range] {
            debug_assert!(slot.mappings > 0);
            slot.mappings -= 1;
            detached |= slot.mappings == 1;
            if slot.mappings == 0 {
                slot.page = None;
            }
        }
        // A lone remaining process cannot receive a wake from any peer.
        // Do not hold the slot lock across a notification.
        if detached {
            self.queue.notify_all(false);
        }
    }

    /// The single-hart process table serializes a fault through commit. Keep
    /// newly allocated data private to the candidate until its last map succeeds.
    pub(super) fn prepare(&self, index: usize) -> AxResult<Arc<DataPage>> {
        if let Some(page) = &self.slots.lock()[index].page {
            return Ok(page.clone());
        }
        let mut page = DataPage::allocate(None)?;
        Arc::get_mut(&mut page).expect("unpublished page").kind = PageKind::SharedAnon;
        Ok(page)
    }

    pub(super) fn publish(&self, index: usize, page: &Arc<DataPage>) {
        let mut slots = self.slots.lock();
        let slot = &mut slots[index];
        debug_assert!(slot.mappings > 0);
        if let Some(existing) = &slot.page {
            debug_assert!(Arc::ptr_eq(existing, page));
        } else {
            slot.page = Some(page.clone());
        }
    }
}
