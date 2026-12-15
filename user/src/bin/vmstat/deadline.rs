//! Wait for a deadline on a cold shared word. No peer sends a notification.
use super::{anonymous, check, PAGE};
use core::sync::atomic::{AtomicUsize, Ordering};
use mini_user::*;

const COMPLETED: i32 = 71;

fn measure(base: usize, duration: usize) -> Result<usize, isize> {
    let start = monotonic_ns()?;
    let deadline = start.checked_add(duration).ok_or(EINVAL)?;
    let result = wait_word_until(base, 0, deadline);
    let finish = monotonic_ns()?;
    if result != ETIMEDOUT || finish < deadline {
        return Err(EIO);
    }
    Ok(finish - start)
}

pub(super) fn run(argument: &str) -> Result<i32, isize> {
    let ms = argument.parse::<usize>().map_err(|_| EINVAL)?;
    if !(1..=5000).contains(&ms) || !argument.bytes().all(|b| b.is_ascii_digit()) {
        return Err(EINVAL);
    }
    monotonic_ns()?; // Older kernels report ENOSYS before we map or fork.
    let before = vmstat();
    let elapsed = anonymous(MAP_SHARED, PAGE, |base| {
        // The second, naturally aligned word is separate from the u32 key.
        let elapsed = unsafe { AtomicUsize::from_ptr((base + 8) as *mut usize) };
        let child = fork();
        check(child)?;
        if child == 0 {
            match measure(base, ms * 1_000_000) {
                Ok(ns) => {
                    elapsed.store(ns, Ordering::Release);
                    exit(COMPLETED);
                }
                Err(_) => exit(1),
            }
        }
        let mut status = 0;
        let collected = waitpid(child as usize, &mut status);
        check(collected)?;
        if collected != child || status != COMPLETED || wake_word(base, 1) != 0 {
            return Err(EIO);
        }
        Ok(elapsed.load(Ordering::Acquire))
    })?;
    let after = vmstat();
    if elapsed < ms * 1_000_000
        || before.resident_pages != after.resident_pages
        || before.heap_limit != after.heap_limit
    {
        return Err(EIO);
    }
    println!(
        "vmstat wait ms={} elapsed_ns={} result={} ({}) stale=0 released=1",
        ms,
        elapsed,
        ETIMEDOUT,
        errno_name(ETIMEDOUT)
    );
    Ok(0)
}
