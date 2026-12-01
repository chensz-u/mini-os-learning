//! RX interrupt notification for the NS16550 on the fixed QEMU virt platform.
//! Read the device that generated the interrupt, independent of the firmware console backend.
use super::{INPUT, READABLE};
use axhal::mem::phys_to_virt;

const BASE: usize = 0x1000_0000;
const IRQ: usize = 10;
const RX_DATA: usize = 0;
const INTERRUPT_ENABLE: usize = 1;
const LINE_CONTROL: usize = 3;
const LINE_STATUS: usize = 5;
#[cfg(feature = "disk-io-audit")]
static INTERRUPTS: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

fn register(offset: usize) -> *mut u8 {
    phys_to_virt((BASE + offset).into()).as_mut_ptr()
}

fn receive_interrupt(enabled: bool) {
    // Change only the received-data interrupt bit.
    let ier = register(INTERRUPT_ENABLE);
    unsafe {
        let old = ier.read_volatile();
        ier.write_volatile(if enabled { old | 1 } else { old & !1 });
    }
}

pub(super) fn init() {
    let _guard = kernel_guard::NoPreemptIrqSave::new();
    // 8N1, divisor latch closed; firmware using semihosting may leave the UART at reset.
    unsafe { register(LINE_CONTROL).write_volatile(3) };
    receive_interrupt(false);
    assert!(
        axhal::irq::register(IRQ, arrived),
        "UART receive interrupt already registered"
    );
}

pub(super) fn read_bytes(bytes: &mut [u8]) -> usize {
    let mut count = 0;
    while count < bytes.len() && unsafe { register(LINE_STATUS).read_volatile() & 1 != 0 } {
        bytes[count] = unsafe { register(RX_DATA).read_volatile() };
        count += 1;
    }
    count
}

fn arrived() {
    // RX is level-triggered. The reader consumes the bytes in process context.
    receive_interrupt(false);
    #[cfg(feature = "disk-io-audit")]
    INTERRUPTS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    READABLE.notify_all(false);
}

pub(super) fn ready() -> bool {
    // WaitQueue invokes this predicate with interrupts masked and its queue locked.
    let input = INPUT.lock();
    if input.start < input.end {
        return true;
    }
    receive_interrupt(true);
    unsafe { register(LINE_STATUS).read_volatile() & 1 != 0 }
}

#[cfg(feature = "disk-io-audit")]
pub(super) fn count() -> usize {
    INTERRUPTS.load(core::sync::atomic::Ordering::Relaxed)
}
