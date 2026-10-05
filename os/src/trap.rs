use crate::{println, task};
use core::arch::asm;
#[no_mangle]
pub extern "C" fn trap_handler(ctx: &task::Context) -> *const task::Context {
    let cause: usize;
    let value: usize;
    #[cfg(switch_probe)]
    let user_satp: usize;
    unsafe {
        crate::mm::kernel::assert_active();
        assert_eq!(ctx.status & (1 << 8), 0, "user trap SPP");
        asm!("csrr {}, scause",out(reg) cause);
        asm!("csrr {}, stval",out(reg) value);
        if task::paged() {
            extern "C" {
                static transition: u8;
            }
            assert_eq!(
                ctx as *const _ as usize,
                core::ptr::addr_of!(transition) as usize
            );
            assert_eq!(ctx.status & (1 << 18), 0);
            let selected = (core::ptr::addr_of!(transition) as *const usize)
                .add(35)
                .read();
            assert_eq!(
                selected,
                task::TASKS[task::CURRENT]
                    .memory
                    .as_ref()
                    .expect("running address space")
                    .token()
            );
            assert_ne!(selected, crate::mm::kernel::token());
        }
        #[cfg(switch_probe)]
        {
            extern "C" {
                static transition: u8;
            }
            user_satp = (core::ptr::addr_of!(transition) as *const usize)
                .add(35)
                .read();
            assert_eq!(user_satp >> 60, 8);
            assert_ne!(user_satp, crate::mm::kernel::token());
            SWITCH_ENTRIES += 1;
            if cause == ((1usize << 63) | 5) {
                SWITCH_TIMERS += 1;
            }
            if cause == 8 && ctx.x[17] == mini_abi::WAITPID_BLOCK {
                SWITCH_WAITS += 1;
            }
            if matches!(cause, 12 | 13 | 15) {
                SWITCH_FAULTS += 1;
            }
        }
        task::TASKS[task::CURRENT].ctx = *ctx;
        #[cfg(switch_probe)]
        if matches!(cause, 12 | 13 | 15) {
            println!(
                "[ufault] privilege=0 mode={} user={:#x} kernel={:#x}",
                user_satp >> 60,
                user_satp,
                crate::mm::kernel::token()
            );
        }
        match cause {
            8 => {
                task::TASKS[task::CURRENT].ctx.pc += 4;
                let x = ctx.x;
                let result = crate::syscall::dispatch(x[17], [x[10], x[11], x[12]]);
                if task::TASKS[task::CURRENT].state != task::State::Waiting
                    && !(matches!(x[17], mini_abi::EXEC | mini_abi::EXECV) && result == 0)
                {
                    task::TASKS[task::CURRENT].ctx.x[10] = result as usize;
                }
                task::next(x[17] == mini_abi::YIELD || x[17] == mini_abi::EXIT)
            }
            c if c == (1usize << 63) | 5 => {
                task::tick();
                task::next(true)
            }
            13 | 15 => {
                #[cfg(frame_audit)]
                let scoped = crate::frame_audit::begin(usize::MAX);
                let result = task::TASKS[task::CURRENT]
                    .memory
                    .as_mut()
                    .ok_or(crate::mm::AccessError::Fault)
                    .and_then(|mem| mem.fault(value, cause == 15));
                #[cfg(frame_audit)]
                if scoped {
                    crate::frame_audit::finish();
                }
                match result {
                    Ok(()) => task::next(false),
                    Err(error) => {
                        let code = if error.errno() == mini_abi::ENOMEM {
                            mini_abi::ENOMEM as i32
                        } else {
                            -11
                        };
                        if code == -11 {
                            println!(
                                "[fault] {} cause={} pc={:#x} address={:#x}",
                                task::TASKS[task::CURRENT].name,
                                cause,
                                ctx.pc,
                                value
                            );
                        } else {
                            println!(
                                "[vmfault] {} cause={} error={:?} exit={}",
                                task::TASKS[task::CURRENT].name,
                                cause,
                                error,
                                code
                            );
                        }
                        task::exit_current(code);
                        task::next(true)
                    }
                }
            }
            0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 12 => {
                println!(
                    "[fault] {} cause={} pc={:#x} address={:#x}",
                    task::TASKS[task::CURRENT].name,
                    cause,
                    ctx.pc,
                    value
                );
                task::exit_current(-11);
                task::next(true)
            }
            _ => panic!("unexpected user trap cause={} pc={:#x}", cause, ctx.pc),
        }
    }
}
#[no_mangle]
pub extern "C" fn kernel_fault(
    cause: usize,
    pc: usize,
    value: usize,
    status: usize,
    satp: usize,
) -> ! {
    println!(
        "[kfault] cause={} pc={:#x} address={:#x} privilege={} mode={} satp={:#x} kernel={:#x}",
        cause,
        pc,
        value,
        (status >> 8) & 1,
        satp >> 60,
        satp,
        crate::mm::kernel::token()
    );
    crate::sbi::shutdown()
}

#[cfg(switch_probe)]
static mut SWITCH_ENTRIES: usize = 0;
#[cfg(switch_probe)]
static mut SWITCH_TIMERS: usize = 0;
#[cfg(switch_probe)]
static mut SWITCH_WAITS: usize = 0;
#[cfg(switch_probe)]
static mut SWITCH_FAULTS: usize = 0;
#[cfg(switch_probe)]
pub fn summary() {
    unsafe {
        let counts = (SWITCH_ENTRIES, SWITCH_TIMERS, SWITCH_WAITS, SWITCH_FAULTS);
        println!(
            "[switch] entries={} timers={} waits={} faults={} kernel={:#x}",
            counts.0,
            counts.1,
            counts.2,
            counts.3,
            crate::mm::kernel::current()
        );
    }
}
