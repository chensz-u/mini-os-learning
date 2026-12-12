//! VMSTAT V1 counts MiniOS-owned frames; borrowed kernel mappings have a separate owner.
use super::*;
use kspin::SpinNoIrq;
use mini_abi::VmInfo;

#[derive(Clone, Copy)]
struct Totals {
    data: usize,
    tables: usize,
    peak: usize,
    copied: usize,
    reused: usize,
    lazy: usize,
    eager_bytes: usize,
    last_fork: (usize, usize, usize),
}

static TOTALS: SpinNoIrq<Totals> = SpinNoIrq::new(Totals {
    data: 0,
    tables: 0,
    peak: 0,
    copied: 0,
    reused: 0,
    lazy: 0,
    eager_bytes: 0,
    last_fork: (0, 0, 0),
});

pub(super) fn new_data() {
    let mut g = TOTALS.lock();
    g.data += 1;
    g.peak = g.peak.max(g.data + g.tables);
}

pub(super) fn drop_data() {
    TOTALS.lock().data -= 1;
}

pub(super) struct OwnedTables(usize);

impl OwnedTables {
    pub(super) fn root() -> Self {
        let mut owner = Self(0);
        owner.add(1);
        owner
    }
    pub(super) fn add(&mut self, count: usize) {
        self.0 += count;
        let mut g = TOTALS.lock();
        g.tables += count;
        g.peak = g.peak.max(g.data + g.tables);
    }
}

impl Drop for OwnedTables {
    fn drop(&mut self) {
        TOTALS.lock().tables -= self.0;
    }
}

impl UserMemory {
    pub(super) fn committed_write(&mut self, copied: usize, reused: usize, lazy: usize) {
        if (copied, reused, lazy) == (0, 0, 0) {
            return;
        }
        self.cow_copies += copied;
        self.lazy_allocations += lazy;
        let mut g = TOTALS.lock();
        g.copied += copied;
        g.reused += reused;
        g.lazy += lazy;
    }

    pub(crate) fn committed_fork(&self, eager: bool) {
        let data = if eager {
            self.frames
                .iter()
                .filter(|f| !f.page.shared_mapping())
                .count()
        } else {
            0
        };
        let mut g = TOTALS.lock();
        g.last_fork = (data, self.owned_tables.0, data * 4096);
    }

    pub(super) fn copied_eager_page() {
        TOTALS.lock().eager_bytes += 4096;
    }

    pub fn copy_vm_info(&mut self, address: usize) -> AxResult {
        const SIZE: usize = core::mem::size_of::<VmInfo>();
        const _: () = assert!(SIZE == 23 * core::mem::size_of::<usize>());
        self.prepare_write(address, SIZE)?;
        let mut info = self.vm_info();
        // V1 is repr(C), entirely initialized machine words without padding.
        self.copy(
            address.into(),
            (&mut info as *mut VmInfo).cast(),
            SIZE,
            true,
        )
    }

    pub fn vm_info(&self) -> VmInfo {
        let g = *TOTALS.lock();
        let mut shared = 0;
        let mut cow = 0;
        let mut heap_pages = 0;
        for f in &self.frames {
            shared += usize::from(DataPage::leaf_count(&f.page) > 1);
            if !f.page.shared_mapping() && f.flags.contains(MappingFlags::WRITE) {
                let actual = self.table.query(f.address.into()).expect("owned page").1;
                cow += usize::from(!actual.contains(MappingFlags::WRITE));
            }
            heap_pages += usize::from((self.heap_base..self.program_break).contains(&f.address));
        }
        VmInfo {
            version: 1,
            global_frames: g.data + g.tables,
            global_data_frames: g.data,
            global_table_frames: g.tables,
            peak_frames: g.peak,
            resident_pages: self.frames.len(),
            heap_base: self.heap_base,
            brk: self.program_break,
            heap_limit: self.heap_limit(),
            heap_reserved_pages: (self.program_break - self.heap_base).div_ceil(4096),
            heap_resident_pages: heap_pages,
            shared_pages: shared,
            cow_pages: cow,
            cow_copies: g.copied,
            cow_reuses: g.reused,
            lazy_allocations: g.lazy,
            eager_bytes: g.eager_bytes,
            last_fork_data: g.last_fork.0,
            last_fork_tables: g.last_fork.1,
            last_fork_bytes: g.last_fork.2,
            fork_mode: usize::from(cfg!(feature = "eager-fork")),
            process_cow_copies: self.cow_copies,
            process_lazy: self.lazy_allocations,
        }
    }
}

pub fn live_frames() -> (usize, usize) {
    let g = TOTALS.lock();
    (g.data, g.tables)
}
