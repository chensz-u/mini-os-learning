//! One registration per single-threaded process. A registration belongs to
//! the shared object and byte offset, never to a particular virtual address.
use super::{CAPACITY, TABLE, wait_io, with_memory};
use crate::memory::SharedWord;
use axhal::time::monotonic_time_nanos as now;
use kspin::SpinNoIrq;
use mini_abi::{EAGAIN, EINVAL, EPIPE, ETIMEDOUT};

// QEMU virt RV64: supervisor timer interrupt. Keep the registered ArceOS
// handler responsible for rearming the hardware and scheduling each tick.
const TIMER_IRQ: usize = (1 << (usize::BITS - 1)) | 5;
static ARCEOS_TICK: SpinNoIrq<Option<fn()>> = SpinNoIrq::new(None);

pub(crate) fn init_word_timer() {
    // The guard prevents delivery between taking and replacing the handler.
    let mut saved = ARCEOS_TICK.lock();
    assert!(saved.is_none());
    *saved = Some(axhal::irq::unregister(TIMER_IRQ).expect("ArceOS periodic timer"));
    assert!(axhal::irq::register(TIMER_IRQ, tick));
}

fn tick() {
    let previous = ARCEOS_TICK.lock().expect("timer installed");
    previous();
    let selected = {
        let mut pending = PENDING.lock();
        let at = now();
        if at < pending.earliest {
            return;
        }
        pending.finish(at, |_| None)
    };
    notify(selected);
}

struct Registration {
    slot: usize,
    word: SharedWord,
    deadline: u64,
}

// FIFO selection, independent of PID or task slot. A waiter cannot reuse
// its slot before consuming its result, even if notified before queue entry.
struct Pending {
    earliest: u64,
    ordered: [Option<Registration>; CAPACITY],
    results: [Option<isize>; CAPACITY],
}

static PENDING: SpinNoIrq<Pending> = SpinNoIrq::new(Pending {
    earliest: u64::MAX,
    ordered: [const { None }; CAPACITY],
    results: [None; CAPACITY],
});

impl Pending {
    fn register(&mut self, entry: Registration) {
        debug_assert!(self.results[entry.slot].is_none());
        let free = self
            .ordered
            .iter_mut()
            .find(|r| r.is_none())
            .expect("at most one registration per process");
        self.earliest = self.earliest.min(entry.deadline);
        *free = Some(entry);
    }

    // Resolve each wait at most once and compact the survivors in order.
    // No allocation, no sequence counter and no queue lock under PENDING.
    fn finish(
        &mut self,
        at: u64,
        mut decide: impl FnMut(&Registration) -> Option<isize>,
    ) -> [bool; CAPACITY] {
        self.earliest = u64::MAX;
        let mut notify = [false; CAPACITY];
        let mut dst = 0;
        for src in 0..CAPACITY {
            let Some(entry) = self.ordered[src].take() else {
                break;
            };
            // A late wake must not consume the caller's quota, even between
            // the deadline and the next periodic interrupt.
            let outcome = if at >= entry.deadline {
                Some(ETIMEDOUT)
            } else {
                decide(&entry)
            };
            if let Some(result) = outcome {
                self.results[entry.slot] = Some(result);
                notify[entry.slot] = true;
            } else {
                self.earliest = self.earliest.min(entry.deadline);
                self.ordered[dst] = Some(entry);
                dst += 1;
            }
        }
        notify
    }
}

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

/// An explicit wake has already removed its registration, so it wins
/// over a later peer detach, even if the waiter has not run yet.
pub(super) fn after_detach() {
    let selected = PENDING
        .lock()
        .finish(now(), |entry| (!entry.word.has_peer()).then_some(EPIPE));
    notify(selected);
}

pub(super) fn wait(
    pid: usize,
    address: usize,
    expected: usize,
    until: Option<usize>,
) -> Result<isize, isize> {
    let deadline = match until {
        None => u64::MAX,
        Some(t) if t <= isize::MAX as usize => t as u64,
        Some(_) => return Err(EINVAL),
    };
    let expected = u32::try_from(expected).map_err(|_| EINVAL)?;
    let slot = {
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
        if deadline <= now() {
            return Err(ETIMEDOUT);
        }
        PENDING.lock().register(Registration {
            slot,
            word,
            deadline,
        });
        slot
    };

    wait_io(pid, &QUEUES[slot], || {
        PENDING.lock().results[slot].is_some()
    });
    let status = PENDING.lock().results[slot].take().expect("completed wait");
    if status < 0 { Err(status) } else { Ok(status) }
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
    let selected = PENDING.lock().finish(now(), |entry| {
        if count < limit && entry.word.matches(&word) {
            count += 1;
            Some(0)
        } else {
            None
        }
    });
    notify(selected);
    Ok(count as isize)
}
