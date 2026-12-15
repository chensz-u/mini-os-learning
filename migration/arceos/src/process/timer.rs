//! Single periodic IRQ shared by word waits and child waits on RV64 virt.
use super::{CAPACITY, State, TABLE, notify, word};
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

    let mut due = [false; CAPACITY];
    {
        let mut table = TABLE.lock();
        for (slot, wake) in table.slots.iter_mut().zip(&mut due) {
            let Some(p) = slot else { continue };
            if let State::WaitingChild { deadline, .. } = &mut p.state {
                *wake = deadline.take_if(|t| at >= *t).is_some();
            }
        }
    }
    notify(due);
}
