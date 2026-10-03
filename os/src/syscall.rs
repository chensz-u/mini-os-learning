use crate::task::{CURRENT, TASKS};
use mini_abi::*;
pub unsafe fn dispatch(id: usize, args: [usize; 3]) -> isize {
    match id {
        WRITE => {
            if args[2] > 65536 {
                return EINVAL;
            }
            if args[0] >= 3 {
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
                let bytes = match mem.copy_in(args[1], args[2]) {
                    Ok(b) => b,
                    Err(e) => return e,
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
                let mut bytes = [0u8; 512];
                while at < args[2] {
                    let count = core::cmp::min(512, args[2] - at);
                    if let Err(e) = mem.copy_in_into(args[1] + at, &mut bytes[..count]) {
                        return e;
                    }
                    for &byte in &bytes[..count] {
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
            if args[0] == 0 {
                if args[2] == 0 {
                    return 0;
                }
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
            #[cfg(test_hooks)]
            if args[2] != 0 && crate::test_hooks::buffer() {
                return ENOMEM;
            }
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
            let mut bytes = [0u8; 27];
            if let Err(e) = mem.copy_in_into(args[0], &mut bytes[..args[1]]) {
                return e;
            }
            let Ok(name) = core::str::from_utf8(&bytes[..args[1]]) else {
                return EINVAL;
            };
            let Some(fd) = (3..16).find(|&fd| TASKS[CURRENT].files[fd].is_none()) else {
                return EMFILE;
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
        WAITPID_BLOCK => crate::task::wait_blocking(args[0], args[1]),
        #[cfg(test_hooks)]
        1100 => crate::test_hooks::control(args[0], args[1]),
        EXEC => {
            let Some(mem) = &TASKS[CURRENT].memory else {
                return ENOSYS;
            };
            if args[1] > 255 {
                return EINVAL;
            }
            let mut bytes = [0u8; 255];
            if let Err(e) = mem.copy_in_into(args[0], &mut bytes[..args[1]]) {
                return e;
            }
            let Ok(command) = core::str::from_utf8(&bytes[..args[1]]) else {
                return EINVAL;
            };
            crate::task::exec_current(command)
        }
        READDIR => {
            if args[2] > 64 {
                return EINVAL;
            }
            let Some(mem) = &TASKS[CURRENT].memory else {
                return ENOSYS;
            };
            const SIZE: usize = core::mem::size_of::<FileInfo>();
            if !mem.valid(args[1], args[2] * SIZE, true) {
                return EFAULT;
            }
            let mut entries = [FileInfo::default(); 64];
            let count = match crate::fs::directory(args[0], &mut entries[..args[2]]) {
                Ok(n) => n,
                Err(e) => return e,
            };
            let mut bytes = [0u8; 64 * SIZE];
            for (i, entry) in entries[..count].iter().enumerate() {
                let at = i * SIZE;
                bytes[at..at + 32].copy_from_slice(&entry.name);
                bytes[at + 32..at + SIZE].copy_from_slice(&entry.size.to_le_bytes());
            }
            mem.copy_out(args[1], &bytes[..count * SIZE]).unwrap();
            count as isize
        }
        TASKINFO => {
            if args[2] > crate::task::MAX_TASKS {
                return EINVAL;
            }
            let Some(mem) = &TASKS[CURRENT].memory else {
                return ENOSYS;
            };
            const SIZE: usize = core::mem::size_of::<TaskInfo>();
            if !mem.valid(args[1], args[2] * SIZE, true) {
                return EFAULT;
            }
            let mut bytes = [0u8; crate::task::MAX_TASKS * SIZE];
            let mut count = 0;
            for index in args[0]..crate::task::MAX_TASKS {
                if count == args[2] {
                    break;
                }
                let task = &TASKS[index];
                if task.state == crate::task::State::Free {
                    continue;
                }
                let state = match task.state {
                    crate::task::State::Ready => TASK_READY,
                    crate::task::State::Running => TASK_RUNNING,
                    crate::task::State::Zombie => TASK_ZOMBIE,
                    crate::task::State::Waiting => TASK_WAITING,
                    _ => 0,
                };
                let at = count * SIZE;
                for (i, value) in [task.pid, task.parent, state].iter().enumerate() {
                    bytes[at + i * 8..at + i * 8 + 8].copy_from_slice(&value.to_le_bytes());
                }
                bytes[at + 24..at + SIZE].copy_from_slice(&task.name.bytes());
                count += 1;
            }
            mem.copy_out(args[1], &bytes[..count * SIZE]).unwrap();
            count as isize
        }
        MEMINFO => {
            let Some(mem) = &TASKS[CURRENT].memory else {
                return ENOSYS;
            };
            if !mem.valid(args[0], core::mem::size_of::<MemoryInfo>(), true) {
                return EFAULT;
            }
            let info = crate::mm::memory_info();
            let mut bytes = [0u8; 32];
            for (i, value) in [info.total, info.used, info.frames, info.max_tasks]
                .iter()
                .enumerate()
            {
                bytes[i * 8..i * 8 + 8].copy_from_slice(&value.to_le_bytes());
            }
            mem.copy_out(args[0], &bytes).unwrap();
            0
        }
        _ => ENOSYS,
    }
}
