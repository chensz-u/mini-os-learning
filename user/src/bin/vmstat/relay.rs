//! Two single-threaded processes exchange a request and a reply in one page.
use super::{anonymous, check, PAGE};
use core::sync::atomic::{AtomicU32, Ordering};
use mini_user::*;

const ROUNDS: u32 = 32;

#[repr(C)]
struct Mailbox {
    phase: AtomicU32,
    payload: AtomicU32,
}

impl Mailbox {
    fn address(&self) -> usize {
        &self.phase as *const AtomicU32 as usize
    }

    fn publish(&self, phase: u32, value: u32) -> Result<(), isize> {
        // An acquire load that observes this phase must also see the payload.
        self.payload.store(value, Ordering::Relaxed);
        self.phase.store(phase, Ordering::Release);
        check(wake_word(self.address(), 1))
    }

    fn receive(&self, wanted: u32) -> Result<u32, isize> {
        loop {
            let seen = self.phase.load(Ordering::Acquire);
            if seen == wanted {
                return Ok(self.payload.load(Ordering::Relaxed));
            }
            // The single outstanding request permits exactly one phase of lag.
            if seen != wanted - 1 {
                return Err(EIO);
            }
            match wait_word(self.address(), seen) {
                0 | EAGAIN => continue,
                // The last reply can be published just before the peer exits.
                EPIPE if self.phase.load(Ordering::Acquire) == wanted => {
                    return Ok(self.payload.load(Ordering::Relaxed));
                }
                error => return Err(error),
            }
        }
    }

    fn respond(&self) -> Result<(), isize> {
        for round in 1..=ROUNDS {
            let request = self.receive(2 * round - 1)?;
            if request != round {
                return Err(EIO);
            }
            self.publish(2 * round, request * request)?;
        }
        Ok(())
    }

    fn request(&self) -> Result<(u32, u32), isize> {
        let mut sum = 0;
        for round in 1..=ROUNDS {
            self.publish(2 * round - 1, round)?;
            let reply = self.receive(2 * round)?;
            if reply != round * round {
                return Err(EIO);
            }
            sum += reply;
        }
        Ok((self.phase.load(Ordering::Acquire), sum))
    }
}

pub(super) fn run() -> Result<i32, isize> {
    let before = vmstat();
    let mut child = 0;
    let exchange = anonymous(MAP_SHARED, PAGE, |base| {
        // A new aligned, zero-filled shared page is a valid pair of atomic
        // words. Both processes end their borrows before removing the mapping.
        let mailbox = unsafe { &*(base as *const Mailbox) };
        child = fork();
        check(child)?;
        if child == 0 {
            exit(if mailbox.respond().is_ok() { 64 } else { 1 });
        }
        mailbox.request()
    });
    // Unmap before joining: a failed request must also release a sleeping peer.
    let mut status = 0;
    if child > 0 {
        let collected = waitpid(child as usize, &mut status);
        check(collected)?;
        if collected != child {
            return Err(EIO);
        }
    }
    let (phase, sum) = exchange?;
    let after = vmstat();
    if status != 64
        || phase != 2 * ROUNDS
        || after.resident_pages != before.resident_pages
        || after.heap_limit != before.heap_limit
    {
        return Err(EIO);
    }
    println!(
        "vmstat relay rounds={} phase={} sum={} released=1",
        ROUNDS, phase, sum
    );
    Ok(0)
}
