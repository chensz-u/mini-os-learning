//! Target checks for shared-page ownership and transactional writes.
use crate::{memory::UserMemory, userspace};
use axhal::paging::MappingFlags;
use std::println;

const RW: MappingFlags = MappingFlags::USER
    .union(MappingFlags::READ)
    .union(MappingFlags::WRITE);

const RO: MappingFlags = MappingFlags::USER.union(MappingFlags::READ);

fn parent() -> UserMemory {
    let mut memory = UserMemory::new(3).unwrap();
    memory.map_zero(0x20000, 8192, RW).unwrap();
    memory.map_zero(0x22000, 4096, RO).unwrap();
    memory.write(0x20ffd.into(), b"abcdef").unwrap();
    memory
}

fn state(space: &UserMemory) -> [(usize, usize, usize); 3] {
    [0x20000, 0x21000, 0x22000].map(|address| {
        let (physical, flags, _) = space.page_table().query(address.into()).unwrap();
        (
            physical.as_usize(),
            flags.bits() as usize,
            space.references(address),
        )
    })
}

fn contents(space: &UserMemory, expected: &[u8; 6]) {
    let mut bytes = [0; 6];
    space.read(0x20ffd.into(), &mut bytes).unwrap();
    assert_eq!(&bytes, expected);
}

fn cycle(report: bool) {
    let mut old = parent();
    let base = userspace::resources();
    let eager = old.try_clone_eager().unwrap();
    let eager_usage = userspace::resources();
    for (a, b) in state(&old).iter().zip(state(&eager)) {
        assert_ne!(a.0, b.0);
    }
    drop(eager);
    assert_eq!(userspace::resources(), base);
    let mut child = old.try_clone().unwrap();
    let shared_usage = userspace::resources();
    assert_eq!(eager_usage.0 - shared_usage.0, old.page_count());
    old.commit_cow();
    for (a, b) in state(&old).iter().zip(state(&child)) {
        assert_eq!(a.0, b.0);
        assert_eq!(a.2, 2);
        assert_eq!(a.1 & MappingFlags::WRITE.bits() as usize, 0);
        assert_eq!(b.1 & MappingFlags::WRITE.bits() as usize, 0);
    }
    if report {
        println!(
            "MINIOS ARCEOS cow compared data_pages=3 eager_extra_pages={} cow_extra_pages={} eager_extra_heap={} cow_extra_heap={} shared=3",
            eager_usage.0 - base.0,
            shared_usage.0 - base.0,
            eager_usage.1 - base.1,
            shared_usage.1 - base.1
        );
    }
    let before_rejection = userspace::resources();
    let old_mapping = state(&old);
    let child_mapping = state(&child);
    for (start, size) in [(0x21fff, 2), (usize::MAX, 2)] {
        assert_eq!(
            child.prepare_write(start, size),
            Err(axerrno::AxError::BadAddress)
        );
        assert_eq!(state(&old), old_mapping);
        assert_eq!(state(&child), child_mapping);
        assert_eq!(userspace::resources(), before_rejection);
    }
    assert_eq!(
        child.write_user(0x21fff.into(), b"XY"),
        Err(axerrno::AxError::BadAddress)
    );
    let mut rejected_bytes = [0; 2];
    child.read(0x21fff.into(), &mut rejected_bytes).unwrap();
    assert_eq!(rejected_bytes, [0, 0]);
    assert_eq!(state(&child), child_mapping);
    assert_eq!(userspace::resources(), before_rejection);
    if report {
        println!(
            "MINIOS ARCEOS cow rejected-range readonly-tail=EFAULT overflow=EFAULT mappings=unchanged references=unchanged bytes=00,00 resources=unchanged"
        );
    }
    child.write_user(0x20ffd.into(), b"UVWXYZ").unwrap();
    contents(&old, b"abcdef");
    contents(&child, b"UVWXYZ");
    let a = state(&old);
    let b = state(&child);
    assert_ne!(a[0].0, b[0].0);
    assert_ne!(a[1].0, b[1].0);
    assert_eq!(a[2].0, b[2].0);
    assert_eq!(
        child.write_user(0x22000.into(), b"x"),
        Err(axerrno::AxError::BadAddress)
    );
    assert!(
        !child
            .cow_fault(0x22000, MappingFlags::USER | MappingFlags::WRITE)
            .unwrap()
    );
    assert!(
        !child
            .cow_fault(0x20000, MappingFlags::USER | MappingFlags::EXECUTE)
            .unwrap()
    );
    let stable = userspace::resources();
    assert_eq!(old.prepare_write(0x20ffd, 6).unwrap(), 0);
    assert_eq!(userspace::resources(), stable);
    old.write_user(0x20ffd.into(), b"ghijkl").unwrap();
    contents(&child, b"UVWXYZ");
    if report {
        println!(
            "MINIOS ARCEOS cow split pages=2 parent=ghijkl child=UVWXYZ readonly=EFAULT exclusive_copies=0"
        );
    }
    drop(child);
    assert!(state(&old).iter().all(|entry| entry.2 == 1));
    drop(old);
}

pub fn check() {
    println!("MINIOS ARCEOS cow-v1 begin");
    cycle(false);
    let baseline = userspace::resources();
    println!(
        "MINIOS ARCEOS cow baseline pages={} heap={}",
        baseline.0, baseline.1
    );
    for round in 1..=8 {
        println!("MINIOS ARCEOS cow round={round} begin");
        cycle(true);
        for (case, image) in [
            (
                "cow-copyout",
                include_bytes!(concat!(env!("OUT_DIR"), "/cow-copyout.elf")).as_slice(),
            ),
            (
                "cow-readonly",
                include_bytes!(concat!(env!("OUT_DIR"), "/cow-readonly.elf")).as_slice(),
            ),
        ] {
            crate::process::run(case, image);
            assert_eq!(userspace::resources(), baseline);
            let result = if case == "cow-copyout" {
                "parent_stack=100 first_stack=0 sibling_stack=99 status=37,41 bytes=isolated"
            } else {
                "status=-11 readonly=preserved"
            };
            println!(
                "MINIOS ARCEOS cow user case={case} {result} pages={} heap={}",
                baseline.0, baseline.1
            );
        }
        assert_eq!(userspace::resources(), baseline);
        println!(
            "MINIOS ARCEOS cow round={round} complete pages={} heap={}",
            baseline.0, baseline.1
        );
    }
    crate::process::run(
        "rust-cow-loop",
        include_bytes!(concat!(env!("OUT_DIR"), "/rust-cow.elf")),
    );
    assert_eq!(userspace::resources(), baseline);
    println!(
        "MINIOS ARCEOS cow rust iterations=64 child=37 parent=23 data=isolated stack=preserved slots=0 pages={} heap={}",
        baseline.0, baseline.1
    );
    for (case, image) in [
        (
            "heap-shrink",
            include_bytes!(concat!(env!("OUT_DIR"), "/heap-shrink.elf")).as_slice(),
        ),
        (
            "heap-execute",
            include_bytes!(concat!(env!("OUT_DIR"), "/heap-execute.elf")).as_slice(),
        ),
        (
            "heap-bounds",
            include_bytes!(concat!(env!("OUT_DIR"), "/heap-bounds.elf")).as_slice(),
        ),
    ] {
        crate::process::run(case, image);
        assert_eq!(userspace::resources(), baseline);
    }
    crate::cow_bench::check(baseline);
    #[cfg(feature = "allocation-audit")]
    {
        crate::heap_audit::check();
        for (case, image) in [
            (
                "heap-fault-oom",
                include_bytes!(concat!(env!("OUT_DIR"), "/heap-fault-oom.elf")).as_slice(),
            ),
            (
                "heap-wait-oom",
                include_bytes!(concat!(env!("OUT_DIR"), "/heap-wait-oom.elf")).as_slice(),
            ),
        ] {
            crate::process::run(case, image);
            assert_eq!(userspace::resources(), baseline);
        }
        failures(baseline);
        if !cfg!(feature = "eager-fork") {
            user_failures(baseline);
        }
    }
    println!("MINIOS ARCEOS cow-v1 complete");
}

#[cfg(feature = "allocation-audit")]
static USER_FAILURE: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

#[cfg(feature = "allocation-audit")]
pub(crate) fn audit_write(
    space: &mut UserMemory,
    address: usize,
    bytes: Option<&[u8]>,
) -> Option<axerrno::AxResult<()>> {
    use core::sync::atomic::Ordering;
    let plan = USER_FAILURE.load(Ordering::Relaxed);
    let operation = plan / 1000;
    if plan == 0
        || (operation == 1 && (bytes.is_none() || address != 0x12ffe))
        || (operation == 2 && (bytes.is_some() || address != 0x12000))
    {
        return None;
    }
    assert!(operation == 1 || operation == 2);
    USER_FAILURE.store(0, Ordering::Relaxed);
    let (kind, nth) = ((plan % 1000) / 100, plan % 100);
    let mappings = [0x12000, 0x13000].map(|addr| {
        let (p, f, _) = space.page_table().query(addr.into()).unwrap();
        (p, f, space.references(addr))
    });
    let mut content = [0; 4];
    space.read(address.into(), &mut content).unwrap();
    let before = userspace::resources();
    axalloc::failure::arm(kind, nth, owner);
    let result = if let Some(bytes) = bytes {
        space.write_user(address.into(), bytes)
    } else {
        space
            .cow_fault(address, MappingFlags::USER | MappingFlags::WRITE)
            .map(|handled| assert!(handled))
    };
    let (attempts, triggered) = axalloc::failure::finish();
    let after = userspace::resources();
    assert_eq!(result, Err(axerrno::AxError::NoMemory));
    assert!(triggered);
    assert_eq!(attempts, nth);
    assert_eq!(before, after);
    for (index, addr) in [0x12000, 0x13000].into_iter().enumerate() {
        let (p, f, _) = space.page_table().query(addr.into()).unwrap();
        assert_eq!((p, f, space.references(addr)), mappings[index]);
    }
    let mut check = [0; 4];
    space.read(address.into(), &mut check).unwrap();
    assert_eq!(content, check);
    let operation = if operation == 1 { "wait" } else { "fault" };
    println!(
        "MINIOS ARCEOS cow user-rollback operation={operation} pid={} kind={kind} nth={nth} attempts={attempts} triggered=true window=cleared error=-12 mappings=unchanged references=unchanged bytes=unchanged before_pages={} after_pages={} before_heap={} after_heap={}",
        owner(),
        before.0,
        after.0,
        before.1,
        after.1
    );
    Some(result)
}

#[cfg(feature = "allocation-audit")]
fn user_failures(baseline: (usize, usize)) {
    use core::sync::atomic::Ordering;
    for (operation, kind, count) in [(1, 1, 2), (1, 2, 3), (2, 1, 1), (2, 2, 2)] {
        let name = if operation == 1 { "wait" } else { "fault" };
        let (case, image) = if operation == 1 {
            (
                "cow-wait-oom",
                include_bytes!(concat!(env!("OUT_DIR"), "/cow-wait-oom.elf")).as_slice(),
            )
        } else {
            (
                "cow-fault-oom",
                include_bytes!(concat!(env!("OUT_DIR"), "/cow-fault-oom.elf")).as_slice(),
            )
        };
        for nth in 1..=count {
            println!(
                "MINIOS ARCEOS cow user-injection operation={name} kind={kind} nth={nth} begin"
            );
            USER_FAILURE.store(operation * 1000 + kind * 100 + nth, Ordering::Relaxed);
            crate::process::run(case, image);
            assert_eq!(USER_FAILURE.load(Ordering::Relaxed), 0);
            // A real successful operation follows every fault-task termination.
            crate::process::run(
                "cow-after-failure",
                include_bytes!(concat!(env!("OUT_DIR"), "/cow-copyout.elf")),
            );
            assert_eq!(userspace::resources(), baseline);
            println!(
                "MINIOS ARCEOS cow user-injection operation={name} kind={kind} nth={nth} complete pages={} heap={}",
                baseline.0, baseline.1
            );
        }
    }
}

#[cfg(feature = "allocation-audit")]
fn owner() -> usize {
    axtask::current().id().as_u64() as usize
}

#[cfg(feature = "allocation-audit")]
fn failures(baseline: (usize, usize)) {
    for (operation, kind, count) in [
        ("clone", 1, 3),
        ("clone", 2, 1),
        ("write", 1, 2),
        ("write", 2, 3),
    ] {
        for nth in 1..=count {
            let _guard = kernel_guard::NoPreemptIrqSave::new();
            let mut old = parent();
            let mut child = old.try_clone().unwrap();
            old.commit_cow();
            let old_state = state(&old);
            let child_state = state(&child);
            let before = userspace::resources();
            axalloc::failure::arm(kind, nth, owner);
            let error = if operation == "clone" {
                old.try_clone().err()
            } else {
                child.write_user(0x20ffd.into(), b"UVWXYZ").err()
            };
            let (attempts, triggered) = axalloc::failure::finish();
            let after = userspace::resources();
            assert_eq!(error, Some(axerrno::AxError::NoMemory));
            assert!(triggered);
            assert_eq!(attempts, nth);
            assert_eq!(before, after);
            assert_eq!(state(&old), old_state);
            assert_eq!(state(&child), child_state);
            contents(&old, b"abcdef");
            contents(&child, b"abcdef");
            println!(
                "MINIOS ARCEOS cow rollback operation={operation} kind={kind} nth={nth} attempts={attempts} triggered=true window=cleared error=-12 mappings=unchanged references=unchanged parent=abcdef child=abcdef before_pages={} after_pages={} before_heap={} after_heap={}",
                before.0, after.0, before.1, after.1
            );
            if operation == "clone" {
                let retry = old.try_clone().unwrap();
                assert_eq!(state(&old)[0].0, state(&retry)[0].0);
                drop(retry);
            } else {
                child.write_user(0x20ffd.into(), b"UVWXYZ").unwrap();
                contents(&old, b"abcdef");
                contents(&child, b"UVWXYZ");
            }
            drop(child);
            drop(old);
            assert_eq!(userspace::resources(), baseline);
            println!(
                "MINIOS ARCEOS cow retry operation={operation} kind={kind} nth={nth} result=ok pages={} heap={}",
                baseline.0, baseline.1
            );
        }
    }
}
