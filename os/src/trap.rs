use crate::{println, task};
use core::arch::asm;
#[no_mangle]
pub extern "C" fn trap_handler(ctx: &task::Context) -> *const task::Context {
    let cause: usize;
    let value: usize;
    unsafe {
        crate::mm::bare();
        asm!("csrr {}, scause",out(reg) cause);
        asm!("csrr {}, stval",out(reg) value);
        task::TASKS[task::CURRENT].ctx = *ctx;
        match cause {
            8 => {
                task::TASKS[task::CURRENT].ctx.pc += 4;
                let x = ctx.x;
                let result = crate::syscall::dispatch(x[17], [x[10], x[11], x[12]]);
                if task::TASKS[task::CURRENT].state != task::State::Waiting
                    && !(x[17] == mini_abi::EXEC && result == 0)
                {
                    task::TASKS[task::CURRENT].ctx.x[10] = result as usize;
                }
                task::next(x[17] == mini_abi::YIELD || x[17] == mini_abi::EXIT)
            }
            c if c == (1usize << 63) | 5 => {
                task::tick();
                task::next(true)
            }
            0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 12 | 13 | 15 => {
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
pub extern "C" fn kernel_fault(cause: usize, pc: usize, value: usize) -> ! {
    panic!(
        "kernel trap cause={} pc={:#x} address={:#x}",
        cause, pc, value
    )
}
