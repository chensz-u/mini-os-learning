//! One registration per single-threaded process. A registration belongs to
//! the shared object and byte offset, never to a particular virtual address.
use super::{CAPACITY, TABLE, wait_io, with_memory};
use crate::memory::SharedWord;
use kspin::SpinNoIrq;
use mini_abi::{EAGAIN, EINVAL, EPIPE};

// A waiting process keeps its own slot. Taking the key commits a wake even
// when the waiter has not yet entered the ArceOS queue. Keep this lock
// separate: the wait predicate must not acquire TABLE during mapping teardown.
static PENDING: SpinNoIrq<[Option<SharedWord>; CAPACITY]> =
    SpinNoIrq::new([const { None }; CAPACITY]);

// A per-slot queue lets a wake leave every unselected task asleep. The
// process cannot be reaped or move to another slot while inside wait_io.
static QUEUES: [axtask::WaitQueue; CAPACITY] = [const { axtask::WaitQueue::new() }; CAPACITY];

fn notify(selected: [bool; CAPACITY]) {
    // Never hold PENDING across notify: wait_until locks the queue first.
    for (queue, ready) in QUEUES.iter().zip(selected) {
        if ready {
            queue.notify_one(false);
        }
    }
}

/// Only committed munmap, exec and exit can remove another process's last
/// access to a word. Leave its key installed so the waiter returns EPIPE.
pub(super) fn after_detach() {
    let selected = PENDING
        .lock()
        .each_ref()
        .map(|entry| entry.as_ref().is_some_and(|word| !word.has_peer()));
    notify(selected);
}

pub(super) fn wait(pid: usize, address: usize, expected: usize) -> Result<isize, isize> {
    let expected = u32::try_from(expected).map_err(|_| EINVAL)?;
    let (slot, word) = {
        // Single hart: a peer cannot store or wake between comparison and
        // registration while TABLE masks interrupts and preemption.
        let table = TABLE.lock();
        let (slot, process) = table
            .iter()
            .enumerate()
            .find_map(|(i, p)| p.as_ref().filter(|p| p.pid == pid).map(|p| (i, p)))
            .expect("current process");
        let word = process.live().space.shared_word(address)?;
        if word.load() != expected {
            return Err(EAGAIN);
        }
        if !word.has_peer() {
            return Err(EPIPE);
        }
        PENDING.lock()[slot] = Some(word.clone());
        (slot, word)
    };

    wait_io(pid, &QUEUES[slot], || {
        PENDING.lock()[slot].is_none() || !word.has_peer()
    });
    // An explicit wake wins even if its sender detached immediately after.
    if PENDING.lock()[slot].take().is_some() {
        return Err(EPIPE);
    }
    Ok(0)
}

pub(super) fn wake(pid: usize, address: usize, limit: usize) -> Result<isize, isize> {
    if limit == 0 {
        return Err(EINVAL);
    }
    // A waiter may still be between registration and queue entry. Keep the
    // slot from being reused for a later wait before its notification.
    let _guard = kernel_guard::NoPreemptIrqSave::new();
    let word = with_memory(pid, |space| space.shared_word(address))?;
    let mut count = 0;
    let mut selected = [false; CAPACITY];
    for (slot, entry) in PENDING.lock().iter_mut().enumerate() {
        if entry.as_ref().is_some_and(|key| key.matches(&word)) {
            *entry = None;
            selected[slot] = true;
            count += 1;
            if count == limit {
                break;
            }
        }
    }
    notify(selected);
    Ok(count as isize)
}
