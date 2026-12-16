//! Bounded memory-operation measurements, not scheduler or hardware benchmarks.
use crate::{memory::UserMemory, userspace};
use axhal::{paging::MappingFlags, time::monotonic_time_nanos};
use std::println;

pub fn check(baseline: (usize, usize)) {
    {
        assert_eq!(crate::memory::live_frames(), (0, 0));
        let start_pages = userspace::resources().0;
        let mut space = UserMemory::new(0).unwrap();
        let base = 0x200000;
        space.init_heap(base).unwrap();
        assert_eq!(space.brk(base + 64 * 4096), (base + 64 * 4096) as isize);
        space.write_user(base.into(), &[7]).unwrap();
        let root = space.page_table_root();
        let used = userspace::resources();
        // Fault out of order, then split two adjacent pages in the original space.
        for index in (1..64).rev() {
            space
                .write_user((base + index * 4096).into(), &[index as u8])
                .unwrap();
            assert_eq!(
                space.page_table_root(),
                root,
                "neighbor fault rebuilt a resident branch"
            );
        }
        let child = space.try_clone().unwrap();
        space.commit_cow();
        let edge = base + 32 * 4096 - 1;
        space.write_user(edge.into(), b"ab").unwrap();
        assert_eq!(space.vm_info().process_cow_copies, 2);
        let mut pair = [0; 2];
        child.read(edge.into(), &mut pair).unwrap();
        assert_eq!(pair, [0, 32]);
        space.read(edge.into(), &mut pair).unwrap();
        assert_eq!(pair, *b"ab");
        drop(child);
        assert_eq!(userspace::resources().0 - used.0, 63);
        let info = space.vm_info();
        let delta = userspace::resources().0 - start_pages;
        assert_eq!(
            (
                info.heap_reserved_pages,
                info.heap_resident_pages,
                info.global_data_frames,
                info.global_table_frames
            ),
            (64, 64, 64, 3)
        );
        assert_eq!((delta, info.global_frames), (67, 67));
        println!(
            "MINIOS ARCEOS heap vmstat reserved={} resident={} data={} tables={} allocator_delta={delta}",
            info.heap_reserved_pages,
            info.heap_resident_pages,
            info.global_data_frames,
            info.global_table_frames
        );
        assert_eq!(space.brk(base), base as isize);
        let empty = userspace::resources();
        assert_eq!(space.brk(base + 1), (base + 1) as isize);
        space.write_user(base.into(), &[11]).unwrap();
        assert_eq!(
            space.page_table_root(),
            root,
            "regrow rebuilt an existing empty branch"
        );
        assert_eq!(userspace::resources().0, empty.0 + 1);
        let info = space.vm_info();
        assert_eq!(
            (
                info.global_data_frames,
                info.global_table_frames,
                info.process_lazy
            ),
            (1, 3, 65)
        );
        println!(
            "MINIOS ARCEOS heap regrow data={} tables={} process_lazy={} root=same",
            info.global_data_frames, info.global_table_frames, info.process_lazy
        );
    }
    assert_eq!(userspace::resources(), baseline);
    for pages in [8usize, 256] {
        let _guard = kernel_guard::NoPreemptIrqSave::new();
        let start = 0x200000usize;
        let mut parent = UserMemory::new(pages).unwrap();
        parent
            .map_zero(
                start,
                pages * 4096,
                MappingFlags::USER | MappingFlags::READ | MappingFlags::WRITE,
            )
            .unwrap();
        let before = userspace::resources();
        let previous = parent.vm_info();
        let begin = monotonic_time_nanos();
        let eager = parent.try_clone_eager().unwrap();
        let eager_ns = monotonic_time_nanos() - begin;
        let eager_usage = userspace::resources();
        let stats = eager.vm_info();
        assert_eq!(stats.eager_bytes - previous.eager_bytes, pages * 4096);
        assert_eq!(
            stats.global_data_frames - previous.global_data_frames,
            pages
        );
        assert_eq!(stats.global_table_frames - previous.global_table_frames, 3);
        for offset in (0..pages * 4096).step_by(4096) {
            assert_ne!(
                parent
                    .page_table()
                    .query((start + offset).into())
                    .unwrap()
                    .0,
                eager.page_table().query((start + offset).into()).unwrap().0
            );
        }
        assert_eq!(eager_usage.0 - before.0, pages + 3);
        drop(eager);
        assert_eq!(userspace::resources(), before);
        println!(
            "MINIOS ARCEOS cow measure mode=eager data_pages={pages} copied_pages={pages} extra_pages={} extra_heap={} elapsed_ns={eager_ns} scope=memory-only",
            eager_usage.0 - before.0,
            eager_usage.1 - before.1
        );
        for writes in [0usize, 1, pages] {
            let begin = monotonic_time_nanos();
            let mut child = parent.try_clone().unwrap();
            parent.commit_cow();
            let clone_ns = monotonic_time_nanos() - begin;
            let cloned = userspace::resources();
            assert_eq!(cloned.0 - before.0, 3);
            let shared = child.vm_info();
            assert_eq!((shared.cow_pages, shared.shared_pages), (pages, pages));
            let begin = monotonic_time_nanos();
            let copies = child.prepare_write(start, writes * 4096).unwrap();
            let write_ns = monotonic_time_nanos() - begin;
            let written = userspace::resources();
            assert_eq!(copies, writes);
            let changed = child.vm_info();
            assert_eq!(changed.cow_copies - shared.cow_copies, writes);
            assert_eq!(changed.process_cow_copies, writes);
            assert_eq!(changed.cow_pages, pages - writes);
            assert_eq!(changed.shared_pages, pages - writes);
            assert_eq!(written.0 - cloned.0, writes);
            if writes == 0 {
                assert_eq!(written, cloned);
            }
            for index in 0..pages {
                let address = start + index * 4096;
                let old = parent.page_table().query(address.into()).unwrap().0;
                let new = child.page_table().query(address.into()).unwrap().0;
                assert_eq!(old == new, index >= writes);
                if index < writes {
                    child.write_user(address.into(), &[99]).unwrap();
                    let mut byte = [0];
                    parent.read(address.into(), &mut byte).unwrap();
                    assert_eq!(byte, [0]);
                    child.read(address.into(), &mut byte).unwrap();
                    assert_eq!(byte, [99]);
                }
            }
            println!(
                "MINIOS ARCEOS cow measure mode=cow data_pages={pages} written_pages={writes} copied_pages={copies} clone_extra_pages={} written_extra_pages={} clone_extra_heap={} written_extra_heap={} clone_ns={clone_ns} prepare_write_ns={write_ns} scope=memory-only",
                cloned.0 - before.0,
                written.0 - before.0,
                cloned.1 - before.1,
                written.1 - before.1
            );
            drop(child);
            let unique = parent.vm_info();
            parent.prepare_write(start, 1).unwrap();
            parent.prepare_write(start, 1).unwrap();
            assert_eq!(parent.vm_info().cow_reuses, unique.cow_reuses + 1);
            assert_eq!(userspace::resources(), before);
        }
        drop(parent);
        assert_eq!(userspace::resources(), baseline);
        println!(
            "MINIOS ARCEOS cow measure data_pages={pages} complete pages={} heap={}",
            baseline.0, baseline.1
        );
    }
}
