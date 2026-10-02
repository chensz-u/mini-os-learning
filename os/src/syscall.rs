use crate::task::{CURRENT, TASKS};
use mini_abi::*;
pub unsafe fn dispatch(id: usize, args: [usize; 3]) -> isize {
    match id {
        WRITE => {
            if args[0] >= 3 {
                if args[2] > 65536 {
                    return EINVAL;
                }
                let Some(file) = TASKS[CURRENT]
                    .files
                    .get(args[0])
                    .and_then(|f| f.as_ref())
                    .cloned()
                else {
                    return EBADF;
                };
                let Some(mem) = &TASKS[CURRENT].memory else {
                    return ENOSYS;
                };
                if !mem.valid(args[1], args[2], false) {
                    return EFAULT;
                }
                let Ok(bytes) = mem.copy_in(args[1], args[2]) else {
                    return ENOMEM;
                };
                return match file.lock().write(&bytes) {
                    Ok(n) => n as isize,
                    Err(error) => error,
                };
            }
            if args[0] != 1 && args[0] != 2 {
                return EBADF;
            }
            let task = &TASKS[CURRENT];
            if let Some(mem) = &task.memory {
                if !mem.valid(args[1], args[2], false) {
                    return EFAULT;
                }
                let mut at = 0;
                while at < args[2] {
                    let count = core::cmp::min(512, args[2] - at);
                    let Ok(bytes) = mem.copy_in(args[1] + at, count) else {
                        return ENOMEM;
                    };
                    for byte in bytes {
                        crate::sbi::putchar(byte);
                    }
                    at += count;
                }
                return args[2] as isize;
            }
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
            crate::task::exit_current(args[0] as i32);
            0
        }
        YIELD => 0,
        GETPID => TASKS[CURRENT].pid as isize,
        READ => {
            if args[2] > 65536 {
                return EINVAL;
            }
            let Some(mem) = &TASKS[CURRENT].memory else {
                return ENOSYS;
            };
            if !mem.valid(args[1], args[2], true) {
                return EFAULT;
            }
            if args[2] == 0 {
                return 0;
            }
            if args[0] == 0 {
                let c = crate::sbi::call(2, 0, 0, 0);
                if c == usize::MAX {
                    return 0;
                }
                mem.copy_out(args[1], &[c as u8]).unwrap();
                return 1;
            }
            let Some(file) = TASKS[CURRENT]
                .files
                .get(args[0])
                .and_then(|f| f.as_ref())
                .cloned()
            else {
                return EBADF;
            };
            let mut bytes = alloc::vec::Vec::new();
            if bytes.try_reserve_exact(args[2]).is_err() {
                return ENOMEM;
            }
            bytes.resize(args[2], 0);
            let count = match file.lock().read(&mut bytes) {
                Ok(n) => n,
                Err(error) => return error,
            };
            mem.copy_out(args[1], &bytes[..count]).unwrap();
            count as isize
        }
        OPEN => {
            if args[1] > 27 {
                return EINVAL;
            }
            let Some(mem) = &TASKS[CURRENT].memory else {
                return ENOSYS;
            };
            let Ok(bytes) = mem.copy_in(args[0], args[1]) else {
                return EFAULT;
            };
            let Ok(name) = core::str::from_utf8(&bytes) else {
                return EINVAL;
            };
            let Some(fd) = (3..16).find(|&fd| TASKS[CURRENT].files[fd].is_none()) else {
                return -24;
            };
            let file = match crate::fs::open(name, args[2]) {
                Ok(file) => file,
                Err(error) => return error,
            };
            TASKS[CURRENT].files[fd] = Some(alloc::sync::Arc::new(spin::Mutex::new(file)));
            fd as isize
        }
        CLOSE => {
            if args[0] < 3 || args[0] >= 16 {
                return EBADF;
            }
            if TASKS[CURRENT].files[args[0]].take().is_none() {
                return EBADF;
            }
            crate::fs::sync();
            0
        }
        SHUTDOWN => {
            if TASKS[CURRENT].pid != 1 {
                return -1;
            }
            crate::fs::sync();
            crate::println!("RESULT {} session-complete", crate::CASE);
            crate::sbi::shutdown()
        }
        FORK => crate::task::fork_current(),
        WAITPID => crate::task::wait_current(args[0], args[1]),
        EXEC => {
            let Some(mem) = &TASKS[CURRENT].memory else {
                return ENOSYS;
            };
            if args[1] > 255 {
                return EINVAL;
            }
            let Ok(bytes) = mem.copy_in(args[0], args[1]) else {
                return EFAULT;
            };
            let Ok(command) = core::str::from_utf8(&bytes) else {
                return EINVAL;
            };
            crate::task::exec_current(command)
        }
        _ => ENOSYS,
    }
}
