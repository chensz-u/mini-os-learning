//! Single periodic IRQ shared by word waits and child waits on RV64 virt.
use super::{EVENTS, TABLE, word};
use axhal::time::monotonic_time_nanos as now;
use kspin::SpinNoIrq;

// QEMU virt RV64: supervisor timer interrupt. Keep the registered ArceOS
// handler responsible for rearming the hardware and scheduling each tick.
const TIMER_IRQ: usize = (1 << (usize::BITS - 1)) | 5;
static ARCEOS_TICK: SpinNoIrq<Option<fn()>> = SpinNoIrq::new(None);

pub(crate) fn init_timer() {
    // The guard prevents delivery between taking and replacing the handler.
    let mut saved = ARCEOS_TICK.lock();
    assert!(saved.is_none());
    *saved = Some(axhal::irq::unregister(TIMER_IRQ).expect("ArceOS periodic timer"));
    assert!(axhal::irq::register(TIMER_IRQ, tick));
}

fn tick() {
    let previous = ARCEOS_TICK.lock().expect("timer installed");
    previous();
    let at = now();
    word::expire(at);

    // Only eight process slots. Disarm all due alarms under TABLE but
    // release it before acquiring EVENTS (wait_until uses the reverse order).
    let mut due = false;
    {
        let mut table = TABLE.lock();
        for p in table.iter_mut().flatten() {
            if p.child_deadline.is_some_and(|t| at >= t) {
                p.child_deadline = None;
                due = true;
            }
        }
    }
    if due {
        EVENTS.notify_all(false);
    }
}
