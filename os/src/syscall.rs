use crate::{
    println,
    task::{CURRENT, TASKS},
};
use mini_abi::*;
pub unsafe fn dispatch(id: usize, args: [usize; 3]) -> isize {
    match id {
        WRITE => {
            if args[0] != 1 && args[0] != 2 {
                return EBADF;
            }
            let task = &TASKS[CURRENT];
            if learning_core::checked_user_range(
                args[1],
                args[2],
                task.base,
                task.base + crate::task::APP_SIZE,
            )
            .is_err()
            {
                return EFAULT;
            }
            for offset in 0..args[2] {
                crate::sbi::putchar((args[1] as *const u8).add(offset).read());
            }
            args[2] as isize
        }
        EXIT => {
            TASKS[CURRENT].exit = args[0] as i32;
            TASKS[CURRENT].state = crate::task::State::Zombie;
            println!(
                "[task] {} exit={}",
                TASKS[CURRENT].name, TASKS[CURRENT].exit
            );
            0
        }
        YIELD => 0,
        GETPID => (CURRENT + 1) as isize,
        _ => ENOSYS,
    }
}
