//! CPU interrupts and the QEMU virt PLIC. External device IRQs are routed to hart 0.

use axplat::irq::{HandlerTable, IrqHandler, IrqIf};
use core::sync::atomic::{AtomicPtr, Ordering};
use riscv::register::sie;

/// `Interrupt` bit in `scause`
pub(super) const INTC_IRQ_BASE: usize = 1 << (usize::BITS - 1);

/// Supervisor software interrupt in `scause`
#[allow(unused)]
pub(super) const S_SOFT: usize = INTC_IRQ_BASE + 1;

/// Supervisor timer interrupt in `scause`
pub(super) const S_TIMER: usize = INTC_IRQ_BASE + 5;

/// Supervisor external interrupt in `scause`
pub(super) const S_EXT: usize = INTC_IRQ_BASE + 9;

static TIMER_HANDLER: AtomicPtr<()> = AtomicPtr::new(core::ptr::null_mut());

/// The maximum number of IRQs.
pub const MAX_IRQ_COUNT: usize = 1024;

static IRQ_HANDLER_TABLE: HandlerTable<MAX_IRQ_COUNT> = HandlerTable::new();

// QEMU virt enumerates M then S contexts for each hart. MiniOS uses hart 0.
const PLIC_BASE: usize = 0x0c00_0000;
const S_CONTEXT: usize = 1;
const ENABLE: usize = 0x2000 + S_CONTEXT * 0x80;
const THRESHOLD: usize = 0x20_0000 + S_CONTEXT * 0x1000;
const CLAIM_COMPLETE: usize = THRESHOLD + 4;

fn register_at(offset: usize) -> *mut u32 {
    axplat::mem::phys_to_virt((PLIC_BASE + offset).into())
        .as_mut_ptr()
        .cast()
}

fn enable_source(irq: usize, enabled: bool) {
    if irq == 0 || irq >= MAX_IRQ_COUNT {
        return;
    }
    let register = register_at(ENABLE + 4 * (irq / 32));
    let bit = 1u32 << (irq % 32);
    // The fixed single-hart port serializes device registration with IRQs disabled.
    unsafe {
        let current = register.read_volatile();
        if enabled {
            register_at(irq * 4).write_volatile(1);
            register_at(THRESHOLD).write_volatile(0);
            register.write_volatile(current | bit);
        } else {
            register.write_volatile(current & !bit);
        }
    }
}

fn external() {
    let claim = register_at(CLAIM_COMPLETE);
    let source = unsafe { claim.read_volatile() } as usize;
    if source == 0 {
        return;
    }
    if source >= MAX_IRQ_COUNT || !IRQ_HANDLER_TABLE.handle(source) {
        enable_source(source, false);
        warn!("Unhandled IRQ {}", source);
    }
    // Complete only after the device handler has acknowledged or masked its source.
    unsafe {
        core::arch::asm!("fence iorw, iorw", options(nostack));
        claim.write_volatile(source as u32);
    }
}

macro_rules! with_cause {
    ($cause: expr, @S_TIMER => $timer_op: expr, @S_EXT => $ext_op: expr, @EX_IRQ => $plic_op: expr $(,)?) => {
        match $cause {
            S_TIMER => $timer_op,
            S_EXT => $ext_op,
            other => {
                if other & INTC_IRQ_BASE == 0 {
                    // Device-side interrupts read from PLIC
                    $plic_op
                } else {
                    // Other CPU-side interrupts
                    panic!("Unknown IRQ cause: {}", other);
                }
            }
        }
    };
}

pub(super) fn init_percpu() {
    // enable soft interrupts, timer interrupts, and external interrupts
    unsafe {
        sie::set_ssoft();
        sie::set_stimer();
        sie::set_sext();
    }
}

struct IrqIfImpl;

#[impl_plat_interface]
impl IrqIf for IrqIfImpl {
    /// Enables or disables the given IRQ.
    fn set_enable(irq: usize, enabled: bool) {
        enable_source(irq, enabled);
    }

    /// Registers an IRQ handler for the given IRQ.
    ///
    /// It also enables the IRQ if the registration succeeds. It returns `false` if
    /// the registration failed.
    ///
    /// The `irq` parameter has the following semantics
    /// 1. If its highest bit is 1, it means it is an interrupt on the CPU side. Its
    /// value comes from `scause`, where [`S_SOFT`] represents software interrupt
    /// and [`S_TIMER`] represents timer interrupt. If its value is [`S_EXT`], it
    /// means it is an external interrupt, and the real IRQ number needs to
    /// be obtained from PLIC.
    /// 2. If its highest bit is 0, it means it is an interrupt on the device side,
    /// and its value is equal to the IRQ number provided by PLIC.
    fn register(irq: usize, handler: IrqHandler) -> bool {
        with_cause!(
            irq,
            @S_TIMER => TIMER_HANDLER.compare_exchange(core::ptr::null_mut(), handler as *mut _, Ordering::AcqRel, Ordering::Acquire).is_ok(),
            @S_EXT => {
                warn!("External IRQ should be got from PLIC, not scause");
                false
            },
            @EX_IRQ => {
                if IRQ_HANDLER_TABLE.register_handler(irq, handler) {
                    Self::set_enable(irq, true);
                    true
                } else {
                    warn!("register handler for External IRQ {} failed", irq);
                    false
                }
            }
        )
    }

    /// Unregisters the IRQ handler for the given IRQ.
    ///
    /// It also disables the IRQ if the unregistration succeeds. It returns the
    /// existing handler if it is registered, `None` otherwise.
    fn unregister(irq: usize) -> Option<IrqHandler> {
        with_cause!(
            irq,
            @S_TIMER => {
                let handler = TIMER_HANDLER.swap(core::ptr::null_mut(), Ordering::AcqRel);
                if !handler.is_null() {
                    Some(unsafe { core::mem::transmute::<*mut (), IrqHandler>(handler) })
                } else {
                    None
                }
            },
            @S_EXT => {
                warn!("External IRQ should be got from PLIC, not scause");
                None
            },
            @EX_IRQ => {
                Self::set_enable(irq, false);
                IRQ_HANDLER_TABLE.unregister_handler(irq)
            }
        )
    }

    /// Handles the IRQ.
    ///
    /// It is called by the common interrupt handler. It should look up in the
    /// IRQ handler table and calls the corresponding handler. If necessary, it
    /// also acknowledges the interrupt controller after handling.
    fn handle(irq: usize) {
        with_cause!(
            irq,
            @S_TIMER => {
                trace!("IRQ: timer");
                let handler = TIMER_HANDLER.load(Ordering::Acquire);
                if !handler.is_null() {
                    // SAFETY: The handler is guaranteed to be a valid function pointer.
                    unsafe { core::mem::transmute::<*mut (), IrqHandler>(handler)() };
                }
            },
            @S_EXT => external(),
            @EX_IRQ => {
                unreachable!("Device-side IRQs should be handled by triggering the External Interrupt.");
            }
        )
    }
}
