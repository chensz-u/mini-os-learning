//! Fill all eight slots. Seven parents wait for their respective children;
//! the leaf waits for a shared word. No task can exit before all time out.
#![no_std]
#![no_main]

use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use mini_user::*;

const PARENTS: usize = 7;
const ALL: u32 = (1 << PARENTS) - 1;
const SECOND: usize = 1_000_000_000;

fn now() -> usize {
    monotonic_ns().unwrap()
}

fn all_parked(deadline: usize) {
    let mut slots = [TaskInfo::default(); PARENTS + 1];
    loop {
        let n = syscall(TASKINFO, [0, slots.as_mut_ptr() as usize, slots.len()]);
        assert_eq!(n, slots.len() as isize);
        if slots.iter().filter(|p| p.state == TASK_WAITING).count() == PARENTS {
            break;
        }
        assert!(now() < deadline);
        yield_now();
    }
}

fn leaf(key: usize, mask: &AtomicU32, stamp: &AtomicUsize) -> ! {
    // Set the common deadline only after all seven parents have reached
    // the gate. Time spent creating tasks is outside the measurement.
    all_parked(now() + 10 * SECOND);
    let deadline = now() + SECOND;
    stamp.store(deadline, Ordering::Release);
    let count = wake_word(key + 8, PARENTS);
    assert_eq!(count, PARENTS as isize);
    println!("USER timers gate={} deadline={}", count, deadline);

    // Waking the gate made the parents ready. Wait for them to enter
    // their respective waitpid calls before blocking on a different key.
    all_parked(deadline);
    let observed = now();
    assert!(observed < deadline);
    let result = wait_word_until(key + 4, 0, deadline);
    let end = now();
    assert_eq!(result, ETIMEDOUT);
    assert!(end >= deadline);

    // Do not finish until even the last parent has seen ETIMEDOUT. A
    // ready child takes priority over a deadline when its parent runs.
    let bits = loop {
        let value = mask.load(Ordering::Acquire);
        if value == ALL {
            break value;
        }
        assert!(matches!(
            wait_word_until(key, value, deadline + 5 * SECOND),
            0 | EAGAIN
        ));
    };
    println!(
        "USER timers leaf={} parked={} observed={} end={} timeout={} mask={}",
        getpid(),
        PARENTS,
        observed,
        end,
        result,
        bits
    );
    exit(80 + PARENTS as i32);
}

fn chain(round: usize) {
    let page = mmap(
        4096,
        PROT_READ | PROT_WRITE,
        MAP_SHARED | MAP_ANONYMOUS,
        usize::MAX,
        0,
    );
    assert!(page > 0);
    let key = page as usize;
    // All descendants inherit the same aligned, initially zero acknowledgement word.
    let mask = unsafe { AtomicU32::from_ptr(key as *mut u32) };
    // +4 is the leaf's timeout key, +8 the startup gate. The naturally
    // aligned timestamp at +16 never aliases a word used for waiting.
    let stamp = unsafe { AtomicUsize::from_ptr((key + 16) as *mut usize) };
    println!("USER timers round={}", round);
    for level in 0..=PARENTS {
        let child = fork();
        if level == PARENTS {
            assert_eq!(child, EAGAIN);
            leaf(key, mask, stamp);
        }
        if child == 0 {
            continue;
        }
        assert!(child > 0);
        assert_eq!(wait_word_until(key + 8, 0, now() + 10 * SECOND), 0);
        let deadline = stamp.load(Ordering::Acquire);
        assert!(now() < deadline);
        let mut status = 12345;
        let result = waitpid_until(child as usize, &mut status, deadline);
        let end = now();
        assert_eq!((result, status), (ETIMEDOUT, 12345));
        assert!(end >= deadline);
        let kept = status;
        mask.fetch_or(1 << level, Ordering::Release);
        assert!(matches!(wake_word(key, 1), 0 | 1));
        let waited = waitpid_until(child as usize, &mut status, deadline + 5 * SECOND);
        assert_eq!((waited, status), (child, 81 + level as i32));
        println!(
            "USER timers parent={} child={} end={} timeout={} kept={} code={}",
            getpid(),
            child,
            end,
            result,
            kept,
            status
        );
        if level != 0 {
            exit(80 + level as i32);
        }
        assert_eq!(mask.load(Ordering::Acquire), ALL);
        assert_eq!(unsafe { munmap(key, 4096) }, 0);
        return;
    }
}

#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let mut baseline = None;
    for round in 0..2 {
        chain(round);
        let mut tasks = [TaskInfo::default(); PARENTS + 1];
        let count = syscall(TASKINFO, [0, tasks.as_mut_ptr() as usize, tasks.len()]);
        assert_eq!(count, 1);
        let mut info = MemoryInfo::default();
        assert_eq!(syscall(MEMINFO, [&mut info as *mut _ as usize, 0, 0]), 0);
        let vm = vmstat();
        let sample = (
            info.frames,
            info.used,
            vm.global_data_frames,
            vm.global_table_frames,
        );
        println!(
            "USER timers stable round={} tasks={} pages={} heap={} data={} tables={}",
            round, count, sample.0, sample.1, sample.2, sample.3
        );
        assert_eq!(*baseline.get_or_insert(sample), sample);
    }
    0
}
