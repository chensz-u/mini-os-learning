//! Only the short deadline can make progress: the two other user tasks
//! are blocked in waitpid and on the same shared word respectively.
use super::*;

const LONG: usize = 60_000_000_000;
const SHORT: usize = 40_000_000;

pub(super) fn check() {
    let key = map(1, SHARED);
    let now = monotonic_ns().unwrap();
    assert!(monotonic_ns().unwrap() >= now);
    assert_eq!(syscall(MONOTONIC_NS, [1, 0, 0]), EINVAL);
    assert_eq!(syscall(WAIT_WORD, [key, 0, 1]), EINVAL);
    assert_eq!(wait_word_until(key, 0, usize::MAX), EINVAL);
    assert_eq!(wait_word_until(key + 1, 0, now), EINVAL);
    let mismatch = wait_word_until(key, 1, 0);
    let alone = wait_word_until(key, 0, now);
    assert_eq!((mismatch, alone), (EAGAIN, EPIPE));
    residency(key, [0]);
    println!(
        "USER ipc timed mismatch={} alone={} invalid=4 cold=1",
        mismatch, alone
    );

    let parent = getpid() as usize;
    let early = fork();
    if early == 0 {
        let deadline = monotonic_ns().unwrap() + LONG;
        assert_eq!(wait_word_until(key, 0, 0), ETIMEDOUT);
        assert_eq!(wait_word_until(key, 0, deadline), 0);
        assert!(monotonic_ns().unwrap() < deadline);
        exit(68);
    }
    assert!(early > 0);
    blocked(early as usize);
    let short = fork();
    if short == 0 {
        blocked(parent);
        blocked(early as usize);
        let start = monotonic_ns().unwrap();
        let deadline = start + SHORT;
        let timeout = wait_word_until(key, 0, deadline);
        let end = monotonic_ns().unwrap();
        let retry = wait_word_until(key, 0, deadline);
        println!(
            "USER ipc idle pid={} peers=2 start={} deadline={} end={} timeout={} retry={}",
            getpid(),
            start,
            deadline,
            end,
            timeout,
            retry
        );
        assert_eq!((timeout, retry), (ETIMEDOUT, ETIMEDOUT));
        assert!(end >= deadline);
        residency(key, [0]);
        exit(67);
    }
    assert!(short > 0);
    wait(short as usize, 67);
    blocked(early as usize);
    let count = wake_word(key, usize::MAX);
    assert_eq!(count, 1);
    wait(early as usize, 68);
    let stale = wake_word(key, 1);
    assert_eq!(stale, 0);
    residency(key, [0]);
    println!(
        "USER ipc timed early={} count={} stale={} cold=1",
        early, count, stale
    );

    let detached = fork();
    if detached == 0 {
        blocked(parent);
        exit(69);
    }
    assert!(detached > 0);
    let result = wait_word_until(key, 0, monotonic_ns().unwrap() + LONG);
    assert_eq!(result, EPIPE);
    wait(detached as usize, 69);
    release(key, 1);
    println!("USER ipc timed detached={} wait={}", detached, result);
}

// Reuse the very same process slot and word across early notifications,
// periodic timeouts and the next registration. Neither task spins for time.
pub(super) fn cycles() {
    use core::sync::atomic::Ordering::{Acquire, Release};

    let rounds: usize = option_env!("MINIOS_DEADLINE_ROUNDS")
        .unwrap_or("8")
        .parse()
        .unwrap();
    assert!((1..=65536).contains(&rounds));
    let before = memory();
    let key = map(1, SHARED);
    let ack = key + 4;
    let worker = fork();
    if worker == 0 {
        for i in 0..=rounds {
            let limit = monotonic_ns().unwrap() + LONG;
            assert_eq!(wait_word_until(key, 0, limit), 0);
            let until = monotonic_ns().unwrap() + 50_000_000;
            assert_eq!(wait_word_until(key, 0, until), ETIMEDOUT);
            assert!(monotonic_ns().unwrap() >= until);
            unsafe { word(ack) }.store(i as u32 + 1, Release);
            assert!(matches!(wake_word(ack, 1), 0 | 1));
        }
        assert_eq!(wait_word_until(key, 0, monotonic_ns().unwrap() + LONG), 0);
        exit(70);
    }
    assert!(worker > 0);
    blocked(worker as usize);
    let mut live = None;
    let mut status = 12345;
    let mut shortest = usize::MAX;
    let start = monotonic_ns().unwrap();
    for i in 0..=rounds {
        let limit = monotonic_ns().unwrap() + LONG;
        assert_eq!(wake_word(key, 1), 1);
        // The worker cannot exit before the final wake. Let the parent's
        // shorter child deadline run alongside the worker's word timer.
        let sent = monotonic_ns().unwrap();
        let until = sent + 10_000_000;
        let joined = waitpid_until(worker as usize, &mut status, until);
        let resumed = monotonic_ns().unwrap();
        assert_eq!((joined, status), (ETIMEDOUT, 12345));
        assert!(resumed >= until);
        shortest = shortest.min(resumed - sent);
        let value = loop {
            let current = unsafe { word(ack) }.load(Acquire);
            if current != i as u32 {
                break current;
            }
            assert!(matches!(wait_word_until(ack, current, limit), 0 | EAGAIN));
        };
        assert_eq!(value, i as u32 + 1);
        blocked(worker as usize);
        assert_eq!(wake_word(ack, 1), 0);
        let used = memory();
        assert_eq!(*live.get_or_insert(used), used);
        if i % (rounds / 64).max(1) == 0 || i == rounds {
            println!(
                "USER ipc cycle={} worker={} ack={} elapsed_ns={} pages={} heap={} data={} tables={}",
                i, worker, value, monotonic_ns().unwrap() - start, used.0, used.1, used.2, used.3
            );
        }
    }
    println!(
        "USER ipc joins={} worker={} status={} min_ns={}",
        rounds + 1,
        worker,
        status,
        shortest
    );
    assert_eq!(wake_word(key, 1), 1);
    let until = monotonic_ns().unwrap() + LONG;
    assert_eq!(waitpid_until(worker as usize, &mut status, until), worker);
    assert_eq!(status, 70);
    assert_eq!(waitpid(worker as usize, &mut status), ECHILD);
    let stale = wake_word(key, 1);
    assert_eq!(stale, 0);
    release(key, 1);
    assert_eq!(tasks().1, 1);
    let after = memory();
    println!(
        "USER ipc cycles={} stale={} tasks=1 pages={} heap={} data={} tables={}",
        rounds, stale, after.0, after.1, after.2, after.3
    );
    assert_eq!(after, before);
}

// Only the parent can release the target. An unrelated zombie must not
// satisfy the first wait or disappear on a bad status pointer.
pub(super) fn join() {
    let key = map(1, SHARED);
    let parent = getpid() as usize;
    let target = fork();
    if target == 0 {
        let until = monotonic_ns().unwrap() + LONG;
        assert_eq!(wait_word_until(key, 0, until), 0);
        blocked(parent);
        println!(
            "USER ipc join observed parent={} child={}",
            parent,
            getpid()
        );
        exit(72);
    }
    assert!(target > 0);
    let target = target as usize;
    blocked(target);
    let other = fork();
    if other == 0 {
        exit(73);
    }
    assert!(other > 0);
    assert_eq!(zombie(other as usize), 3);
    let mut status = 12345;
    let start = monotonic_ns().unwrap();
    let timeout = waitpid_until(target, &mut status, start + SHORT);
    let elapsed = monotonic_ns().unwrap() - start;
    assert_eq!(timeout, ETIMEDOUT);
    assert!(elapsed >= SHORT);
    assert_eq!(status, 12345);
    let poll = syscall(WAITPID, [target, &mut status as *mut i32 as usize, 0]);
    assert_eq!((poll, status), (EAGAIN, 12345));
    println!(
        "USER ipc join target={} other={} elapsed_ns={} timeout={} status={} poll={}",
        target, other, elapsed, timeout, status, poll
    );

    assert_eq!(syscall(WAITPID_UNTIL, [other as usize, 0, 0]), EFAULT);
    let any = waitpid_until(usize::MAX, &mut status, monotonic_ns().unwrap() + LONG);
    assert_eq!((any, status), (other, 73));
    let first = status;
    let expired = waitpid_until(usize::MAX, &mut status, 0);
    assert_eq!((expired, status), (ETIMEDOUT, first));
    println!(
        "USER ipc join any={} status={} expired={} kept={}",
        any, first, expired, status
    );

    let invalid = waitpid_until(target, &mut status, usize::MAX);
    assert_eq!((invalid, status), (EINVAL, first));
    assert_eq!(wake_word(key, 1), 1);
    let retry = waitpid_until(target, &mut status, monotonic_ns().unwrap() + LONG);
    assert_eq!((retry, status), (target as isize, 72));
    let last = status;
    let duplicate = waitpid_until(target, &mut status, 0);
    assert_eq!((duplicate, status), (ECHILD, last));
    println!(
        "USER ipc join retry={} status={} duplicate={} kept={} invalid={}",
        retry, last, duplicate, status, invalid
    );
    release(key, 1);
    assert_eq!(tasks().1, 1);
}
