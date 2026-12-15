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
