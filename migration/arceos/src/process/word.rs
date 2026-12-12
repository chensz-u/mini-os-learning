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

    wait_io(pid, word.queue(), || {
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
    let word = with_memory(pid, |space| space.shared_word(address))?;
    let mut count = 0;
    for entry in PENDING.lock().iter_mut() {
        if entry.as_ref().is_some_and(|key| key.matches(&word)) {
            *entry = None;
            count += 1;
            if count == limit {
                break;
            }
        }
    }
    // Other offsets and unselected waiters recheck their own registration.
    if count != 0 {
        word.queue().notify_all(false);
    }
    Ok(count as isize)
}
