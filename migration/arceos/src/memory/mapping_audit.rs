//! Target-only allocation checks for mapping metadata and live pages.
use super::{Backing, UserMemory};
use crate::userspace::resources;
use axerrno::AxError;
use axhal::paging::MappingFlags;
use mini_abi::ENOMEM;
use std::println;

const PAGE: usize = 4096;
const BASE: usize = 0x20000;
const CROSS: usize = 0x600000 - 3;

fn owner() -> usize {
    axtask::current().id().as_u64() as usize
}

fn empty() -> UserMemory {
    let mut space = UserMemory::new(0).unwrap();
    space.init_heap(BASE).unwrap();
    space
}

fn metadata(op: &str) {
    let mut space = empty();
    let mut start = 0;
    if op != "map" {
        start = space
            .map_region(3 * PAGE, true, Backing::Anonymous, 0)
            .unwrap();
    }
    let mid = start + PAGE;
    if op == "protect" || op == "unmap" {
        // Force a real vector growth on the next split without assuming a capacity.
        while space.regions.len() < space.regions.capacity() {
            space
                .map_region(PAGE, false, Backing::Anonymous, 0)
                .unwrap();
        }
        space.write_user(mid.into(), b"v").unwrap();
    }
    let attempt = |space: &mut UserMemory| match op {
        "map" => space
            .map_region(PAGE, true, Backing::Anonymous, 0)
            .map(|_| ()),
        "protect" => space.protect(mid, PAGE, false),
        "unmap" => space.unmap(mid, PAGE),
        "fork" => space
            .try_clone()
            .map(|mut child| {
                assert_eq!(child.heap_limit(), start);
                child.unmap(start, 3 * PAGE).unwrap();
                assert_eq!(child.heap_limit(), super::heap::LIMIT);
            })
            .map_err(super::memory_error),
        _ => unreachable!(),
    };
    let root = space.page_table_root();
    let snapshot = space.snapshot();
    let before = resources();
    let layout = (space.heap_limit(), space.regions.len());
    axalloc::failure::arm(2, 1, owner);
    let result = attempt(&mut space);
    assert_eq!(axalloc::failure::finish(), (1, true));
    assert_eq!(result, Err(ENOMEM));
    assert_eq!((space.heap_limit(), space.regions.len()), layout);
    assert_eq!(root, space.page_table_root());
    assert!(space.matches_snapshot(&snapshot));
    assert_eq!(before, resources());
    if !snapshot.is_empty() {
        assert!(space.can_access(mid, 1, MappingFlags::WRITE));
        let mut data = [0];
        space.read(mid.into(), &mut data).unwrap();
        assert_eq!(data, *b"v");
    }
    attempt(&mut space).unwrap();
    match op {
        "map" => assert_eq!(space.heap_limit(), super::heap::LIMIT - PAGE),
        "protect" => {
            assert!(!space.can_access(mid, 1, MappingFlags::WRITE));
            assert!(space.can_access(mid, 1, MappingFlags::READ));
        }
        "unmap" => assert!(!space.can_access(mid, 1, MappingFlags::READ)),
        "fork" => assert_eq!(space.heap_limit(), start),
        _ => unreachable!(),
    }
}

// A shared first page, then a sparse page in the next 2 MiB leaf-table branch.
fn pair() -> (UserMemory, UserMemory) {
    let mut parent = empty();
    let start = 0x600000 - PAGE;
    let bytes = super::heap::LIMIT - start;
    assert_eq!(
        parent.map_region(bytes, true, Backing::Anonymous, 0),
        Ok(start)
    );
    parent.write_user(CROSS.into(), b"old").unwrap();
    let child = parent.try_clone().unwrap();
    parent.commit_cow();
    (parent, child)
}

fn cross(kind: usize, nth: usize) -> usize {
    let (parent, mut child) = pair();
    let snapshot = child.snapshot();
    let root = child.page_table_root();
    let before = resources();
    let frames = super::live_frames();
    let old = child.vm_info();
    axalloc::failure::arm(kind, nth, owner);
    let result = child.write_user(CROSS.into(), b"mapped");
    let (attempts, triggered) = axalloc::failure::finish();
    if nth == usize::MAX {
        assert!(!triggered && attempts > 0);
        result.unwrap();
        return attempts;
    }
    assert_eq!((attempts, triggered), (nth, true));
    assert_eq!(result, Err(AxError::NoMemory));
    assert_eq!(resources(), before);
    assert_eq!(super::live_frames(), frames);
    assert!(child.matches_snapshot(&snapshot));
    assert_eq!(child.page_table_root(), root);
    assert!(child.page_table().query((CROSS + 3).into()).is_err());
    let now = child.vm_info();
    assert_eq!(old.heap_limit, now.heap_limit);
    assert_eq!(old.process_lazy, now.process_lazy);
    assert_eq!(old.process_cow_copies, now.process_cow_copies);
    child.write_user(CROSS.into(), b"mapped").unwrap();
    let mut bytes = [0; 6];
    child.read(CROSS.into(), &mut bytes).unwrap();
    assert_eq!(bytes, *b"mapped");
    parent.read(CROSS.into(), &mut bytes[..3]).unwrap();
    assert_eq!(&bytes[..3], b"old");
    assert!(parent.page_table().query((CROSS + 3).into()).is_err());
    assert_eq!(child.vm_info().process_lazy, old.process_lazy + 1);
    assert_eq!(
        child.vm_info().process_cow_copies,
        old.process_cow_copies + 1
    );
    attempts
}

// Use the same allocation wrappers and page tables as a user fault. Keep
// neighboring mappings alive when checking that a failed fork left no pins.
fn shared_attempt(op: &str, kind: usize, nth: usize) -> usize {
    let mut parent = empty();
    let start = if op == "neighbor" {
        super::heap::LIMIT - 3 * PAGE
    } else {
        CROSS & !(PAGE - 1)
    };
    let span = super::heap::LIMIT - start;
    if op != "reserve" {
        assert_eq!(parent.map_shared_anon(span, true), Ok(start));
    }
    if op == "inherit" || op == "neighbor" {
        parent.write_user(start.into(), b"A").unwrap();
    }
    let mut child = if op == "cross" {
        Some(parent.try_clone().unwrap())
    } else {
        None
    };
    let space = child.as_mut().unwrap_or(&mut parent);
    let snapshot = space.snapshot();
    let root = space.page_table_root();
    let layout = (
        space.heap_limit(),
        space.regions.len(),
        space.vm_info().process_lazy,
    );
    let frames = super::live_frames();
    let before = resources();
    let attempt = |space: &mut UserMemory| -> Result<(), isize> {
        match op {
            "reserve" => space.map_shared_anon(span, true).map(|_| ()),
            "inherit" => space.try_clone().map(drop).map_err(super::memory_error),
            "cross" => space
                .write_user(CROSS.into(), b"shared")
                .map_err(super::memory_error),
            "neighbor" => space
                .write_user((start + PAGE).into(), b"B")
                .map_err(super::memory_error),
            _ => unreachable!(),
        }
    };
    axalloc::failure::arm(kind, nth, owner);
    let result = attempt(space);
    let (attempts, triggered) = axalloc::failure::finish();
    if nth == usize::MAX {
        assert!(!triggered && attempts != 0);
        result.unwrap();
        return attempts;
    }
    assert_eq!((attempts, triggered), (nth, true));
    assert_eq!(result, Err(ENOMEM));
    assert_eq!(resources(), before);
    assert_eq!(super::live_frames(), frames);
    assert_eq!(space.page_table_root(), root);
    assert!(space.matches_snapshot(&snapshot));
    assert_eq!(
        (
            space.heap_limit(),
            space.regions.len(),
            space.vm_info().process_lazy
        ),
        layout
    );
    if op == "cross" {
        assert!(space.is_lazy(CROSS) && space.is_lazy(CROSS + 3));
    }
    attempt(space).unwrap();
    match op {
        "reserve" => {
            assert!(parent.is_lazy(start));
            assert_eq!(layout.0 - parent.heap_limit(), span);
            assert_eq!(super::live_frames(), frames);
        }
        "inherit" => {
            let owned = super::live_frames().0;
            parent.unmap(start, PAGE).unwrap();
            // A leaked child range would still pin this page even though
            // neither fork attempt produced a surviving child address space.
            assert_eq!(super::live_frames().0 + 1, owned);
            assert!(parent.is_lazy(start + PAGE));
        }
        "cross" => {
            drop(child);
            assert!(parent.is_lazy(CROSS) && parent.is_lazy(CROSS + 3));
            let mut bytes = [0; 6];
            parent.read_user(CROSS, &mut bytes).unwrap();
            assert_eq!(&bytes, b"shared");
        }
        "neighbor" => {
            let mut bytes = [0; 2];
            parent.read(start.into(), &mut bytes[..1]).unwrap();
            parent.read((start + PAGE).into(), &mut bytes[1..]).unwrap();
            assert_eq!(&bytes, b"AB");
        }
        _ => unreachable!(),
    }
    attempts
}

fn shared_rollback(stable: (usize, usize)) {
    for op in ["reserve", "inherit", "cross", "neighbor"] {
        for kind in [1, 2] {
            if op == "reserve" && kind == 1 {
                continue; // reserving a range never populates data or page tables
            }
            let count = shared_attempt(op, kind, usize::MAX);
            assert_eq!(resources(), stable);
            println!("MINIOS ARCEOS mmap shared-profile op={op} kind={kind} attempts={count}");
            for nth in 1..=count {
                assert_eq!(shared_attempt(op, kind, nth), nth);
                assert_eq!(resources(), stable);
                println!(
                    "MINIOS ARCEOS mmap shared-rollback op={op} kind={kind} nth={nth} triggered=true error=-12 root=same pins=same retry=ok pages={} heap={}",
                    stable.0, stable.1
                );
            }
        }
    }
}

pub(crate) fn check(stable: (usize, usize)) {
    for op in ["map", "fork", "protect", "unmap"] {
        metadata(op);
        assert_eq!(resources(), stable);
        println!(
            "MINIOS ARCEOS mmap rollback op={op} kind=2 nth=1 triggered=true error=-12 unchanged=true retry=ok pages={} heap={}",
            stable.0, stable.1
        );
    }
    for kind in [1, 2] {
        let count = cross(kind, usize::MAX);
        assert_eq!(resources(), stable);
        println!("MINIOS ARCEOS mmap profile kind={kind} attempts={count}");
        for nth in 1..=count {
            assert_eq!(cross(kind, nth), nth);
            assert_eq!(resources(), stable);
            println!(
                "MINIOS ARCEOS mmap rollback op=cross kind={kind} nth={nth} triggered=true error=-12 root=same refs=same retry=mapped parent=old pages={} heap={}",
                stable.0, stable.1
            );
        }
    }
    shared_rollback(stable);
}
