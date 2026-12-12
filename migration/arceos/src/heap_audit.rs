//! Allocation failures while materializing a range in a live logical heap.
use crate::{memory::UserMemory, userspace::resources};
use axerrno::AxError;
use axhal::paging::MappingFlags;
use std::println;

const START: usize = 0x400000 - 3;
const END: usize = START + 6;
const BASE: usize = 0x20000;
const RW: MappingFlags = MappingFlags::USER
    .union(MappingFlags::READ)
    .union(MappingFlags::WRITE);

fn owner() -> usize {
    axtask::current().id().as_u64() as usize
}

use core::sync::atomic::{AtomicUsize, Ordering};
static WAIT_PARENT: AtomicUsize = AtomicUsize::new(0);
static STAT_PARENT: AtomicUsize = AtomicUsize::new(0);
static STAT_RETRY: AtomicUsize = AtomicUsize::new(0);
static FAULT_PARENT: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn bind(case: &str, pid: usize) {
    match case {
        "heap-wait-oom" => {
            WAIT_PARENT.store(pid, Ordering::Relaxed);
            STAT_PARENT.store(pid, Ordering::Relaxed);
        }
        "heap-fault-oom" => FAULT_PARENT.store(pid, Ordering::Relaxed),
        _ => {}
    }
}

pub(crate) fn wait(
    space: &mut UserMemory,
    pid: usize,
    address: usize,
    bytes: &[u8],
) -> Option<axerrno::AxResult> {
    if address != 0x3ffffe
        || WAIT_PARENT
            .compare_exchange(pid, 0, Ordering::Relaxed, Ordering::Relaxed)
            .is_err()
    {
        return None;
    }
    Some(inject(space, "wait", address, 3, |s| {
        s.write_user(address.into(), bytes)
    }))
}

pub(crate) fn vmstat(
    space: &mut UserMemory,
    pid: usize,
    address: usize,
) -> Option<axerrno::AxResult> {
    if address != 0x4ffff8 {
        return None;
    }
    if STAT_PARENT
        .compare_exchange(pid, 0, Ordering::Relaxed, Ordering::Relaxed)
        .is_ok()
    {
        let result = inject(space, "vmstat", address, 3, |s| s.copy_vm_info(address));
        STAT_RETRY.store(pid, Ordering::Relaxed);
        return Some(result);
    }
    if STAT_RETRY
        .compare_exchange(pid, 0, Ordering::Relaxed, Ordering::Relaxed)
        .is_ok()
    {
        let result = space.copy_vm_info(address);
        if result.is_ok() {
            let info = space.vm_info();
            println!(
                "MINIOS ARCEOS heap vmstat-retry pid={pid} version={} brk={:#x} heap_resident={} process_lazy={}",
                info.version, info.brk, info.heap_resident_pages, info.process_lazy
            );
        }
        return Some(result);
    }
    None
}

fn committed_stats(space: &UserMemory) -> [usize; 8] {
    let v = space.vm_info();
    [
        v.global_data_frames,
        v.global_table_frames,
        v.cow_copies,
        v.cow_reuses,
        v.lazy_allocations,
        v.process_lazy,
        v.process_cow_copies,
        v.resident_pages,
    ]
}

pub(crate) fn fault(
    space: &mut UserMemory,
    parent: usize,
    address: usize,
    access: MappingFlags,
) -> Option<axerrno::AxResult<bool>> {
    if address != 0x500000
        || parent == 0
        || access != (MappingFlags::USER | MappingFlags::WRITE)
        || FAULT_PARENT
            .compare_exchange(parent, 0, Ordering::Relaxed, Ordering::Relaxed)
            .is_err()
    {
        return None;
    }
    Some(
        inject(space, "fault", address, 2, |s| {
            s.cow_fault(address, access).map(|done| assert!(done))
        })
        .map(|_| true),
    )
}

fn inject(
    space: &mut UserMemory,
    op: &str,
    address: usize,
    nth: usize,
    attempt: impl FnOnce(&mut UserMemory) -> axerrno::AxResult,
) -> axerrno::AxResult {
    let root = space.page_table_root();
    assert_eq!(root, axhal::asm::read_user_page_table());
    let snapshot = space.snapshot();
    let stats = committed_stats(space);
    let before = resources();
    axalloc::failure::arm(2, nth, owner);
    let result = attempt(space);
    assert_eq!(axalloc::failure::finish(), (nth, true));
    assert_eq!(result, Err(AxError::NoMemory));
    assert_eq!(before, resources());
    assert!(space.matches_snapshot(&snapshot));
    assert_eq!(committed_stats(space), stats);
    assert_eq!(space.page_table_root(), root);
    assert_eq!(axhal::asm::read_user_page_table(), root);
    let mut bytes = [1; 4];
    space.read(address.into(), &mut bytes).unwrap();
    assert_eq!(bytes, [0; 4]);
    println!(
        "MINIOS ARCEOS heap user-rollback op={op} pid={} kind=2 nth={nth} triggered=true active_root=same bytes=zero pages={} heap={}",
        owner(),
        before.0,
        before.1
    );
    result
}

fn setup(mixed: bool) -> (UserMemory, UserMemory) {
    let mut parent = UserMemory::new(1).unwrap();
    parent.map_zero(BASE - 4096, 4096, RW).unwrap();
    parent.write((BASE - 1).into(), &[73]).unwrap();
    parent.init_heap(BASE).unwrap();
    let usage = resources();
    assert_eq!(parent.brk(END), END as isize);
    assert_eq!(usage, resources());
    if mixed {
        parent.write_user(START.into(), b"abc").unwrap();
    }
    let child = parent.try_clone().unwrap();
    parent.commit_cow();
    (parent, child)
}

fn bytes(space: &UserMemory) -> [u8; 6] {
    let mut data = [255; 6];
    space.read(START.into(), &mut data).unwrap();
    data
}

// Hold actual guest frames while a mixed COW/lazy transaction is attempted.
// The pressure buffer reserves its descriptors before reducing free memory.
fn physical_pressure(stable: (usize, usize)) {
    let allocator = axalloc::global_allocator();
    let (parent, mut child) = setup(true);
    let old_root = child.page_table_root();
    let old_parent = parent.snapshot();
    let old_child = child.snapshot();
    let original = bytes(&child);
    let mut held = std::vec::Vec::new();
    held.try_reserve_exact(allocator.available_pages()).unwrap();
    let available = allocator.available_pages();
    let limit = 4;
    let mut chunk = 256;
    while allocator.available_pages() > limit {
        let count = chunk.min(allocator.available_pages() - limit);
        match axalloc::GlobalPage::alloc_contiguous(count, 4096) {
            Ok(pages) => {
                let start = pages.start_paddr(axhal::mem::virt_to_phys).as_usize();
                assert!(start >= 0x8020_0000 && start + pages.size() <= 0x8800_0000);
                held.push(pages);
            }
            Err(AxError::NoMemory) if count > 1 => chunk = count / 2,
            Err(error) => panic!("unable to establish physical pressure: {error:?}"),
        }
    }
    let free_before = allocator.available_pages();
    assert_eq!(free_before, limit);
    assert!(allocator.available_bytes() >= 64 * 1024);
    let usage = resources();
    let stats = committed_stats(&child);
    assert_eq!(
        child.write_user(START.into(), b"abcdef"),
        Err(AxError::NoMemory)
    );
    let free_after = allocator.available_pages();
    assert_eq!(free_after, free_before);
    assert_eq!(resources(), usage);
    assert_eq!(committed_stats(&child), stats);
    assert_eq!(child.page_table_root(), old_root);
    assert!(child.matches_snapshot(&old_child) && parent.matches_snapshot(&old_parent));
    assert_eq!(bytes(&child), original);
    drop(held);
    child.write_user(START.into(), b"abcdef").unwrap();
    assert_eq!(bytes(&child), *b"abcdef");
    assert_eq!(bytes(&parent), original);
    drop((old_child, old_parent, child, parent));
    assert_eq!(resources(), stable);
    assert_eq!(crate::memory::live_frames(), (0, 0));
    println!(
        "MINIOS ARCEOS heap pressure held_pages={} free_before={free_before} free_after={free_after} error=-12 retry=abcdef pages={} heap={}",
        available - limit,
        stable.0,
        stable.1
    );
}

pub fn check() {
    let _guard = kernel_guard::NoPreemptIrqSave::new();
    let stable = resources();
    physical_pressure(stable);
    crate::memory::mapping_audit::check(stable);
    for (kind, count) in [(1, 1), (2, 2)] {
        for nth in 1..=count {
            let (mut parent, _) = setup(false);
            let root = parent.page_table_root();
            let usage = resources();
            axalloc::failure::arm(kind, nth, owner);
            let result = parent.write_user(BASE.into(), b"x");
            assert_eq!(axalloc::failure::finish(), (nth, true));
            assert_eq!(result, Err(AxError::NoMemory));
            assert_eq!(parent.page_table_root(), root);
            assert!(parent.page_table().query(BASE.into()).is_err());
            assert_eq!(resources(), usage);
            parent.write_user(BASE.into(), b"x").unwrap();
            let mut byte = [0];
            parent.read(BASE.into(), &mut byte).unwrap();
            assert_eq!(byte, [b'x']);
            assert_eq!(parent.page_table_root(), root);
            drop(parent);
            assert_eq!(resources(), stable);
            println!(
                "MINIOS ARCEOS heap neighbor kind={kind} nth={nth} triggered=true error=-12 root=same retry=x pages={} heap={}",
                stable.0, stable.1
            );
        }
    }
    for mixed in [false, true] {
        let name = if mixed { "shared-lazy" } else { "lazy-lazy" };
        for kind in [1, 2] {
            let count = {
                let (parent, mut child) = setup(mixed);
                axalloc::failure::arm(kind, usize::MAX, owner);
                child.write_user(START.into(), b"abcdef").unwrap();
                let (count, triggered) = axalloc::failure::finish();
                assert!(!triggered && count > 0);
                drop((child, parent));
                count
            };
            assert_eq!(resources(), stable);
            println!("MINIOS ARCEOS heap profile range={name} kind={kind} attempts={count}");
            for nth in 1..=count {
                let (parent, mut child) = setup(mixed);
                let original = bytes(&parent);
                assert_eq!(original, if mixed { *b"abc\0\0\0" } else { [0; 6] });
                assert_eq!(
                    child.page_table().query((START & !4095).into()).is_ok(),
                    mixed
                );
                assert!(child.page_table().query(0x400000.into()).is_err());
                let root = child.page_table_root();
                let parent_state = parent.snapshot();
                let child_state = child.snapshot();
                let usage = resources();
                let stats = committed_stats(&child);
                axalloc::failure::arm(kind, nth, owner);
                let result = child.write_user(START.into(), b"abcdef");
                assert_eq!(axalloc::failure::finish(), (nth, true));
                assert_eq!(result, Err(AxError::NoMemory));
                assert_eq!(child.page_table_root(), root);
                assert_eq!(child.brk(0), END as isize);
                assert!(
                    child.matches_snapshot(&child_state) && parent.matches_snapshot(&parent_state)
                );
                assert_eq!(committed_stats(&child), stats);
                assert_eq!(bytes(&child), original);
                assert_eq!(resources(), usage);
                child.write_user(START.into(), b"abcdef").unwrap();
                assert_eq!(bytes(&child), *b"abcdef");
                assert_eq!(bytes(&parent), original);
                let after = resources();
                child.write_user(START.into(), b"ABCDEF").unwrap();
                assert_eq!(resources(), after);
                assert_eq!(bytes(&child), *b"ABCDEF");
                drop((parent_state, child_state, child, parent));
                assert_eq!(resources(), stable);
                println!(
                    "MINIOS ARCEOS heap rollback range={name} kind={kind} nth={nth} error=-12 triggered=true root=same bytes=unchanged retry=abcdef pages={} heap={}",
                    stable.0, stable.1
                );
            }
        }
    }
}
