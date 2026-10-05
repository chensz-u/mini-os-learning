use crate::{
    fd::Entry,
    pipe::Direction,
    task::{CURRENT, TASKS},
};
use mini_abi::*;
pub unsafe fn dispatch(id: usize, args: [usize; 3]) -> isize {
    #[cfg(frame_audit)]
    let scoped = crate::frame_audit::begin(id);
    let result = dispatch_inner(id, args);
    #[cfg(frame_audit)]
    if scoped {
        crate::frame_audit::finish();
    }
    result
}
unsafe fn dispatch_inner(id: usize, args: [usize; 3]) -> isize {
    match id {
        WRITE => {
            if args[2] > 65536 {
                return EINVAL;
            }
            let Some(entry) = TASKS[CURRENT].files.get(args[0]).and_then(Clone::clone) else {
                return EBADF;
            };
            match entry {
                Entry::ConsoleOut | Entry::ConsoleErr => {
                    if let Some(mem) = TASKS[CURRENT].memory.as_mut() {
                        if !mem.valid(args[1], args[2], false) {
                            return EFAULT;
                        }
                        if let Err(error) = mem.prepare(args[1], args[2], false) {
                            return error.errno();
                        }
                        let mut at = 0;
                        let mut bytes = [0u8; 512];
                        while at < args[2] {
                            let count = core::cmp::min(512, args[2] - at);
                            if let Err(error) = mem.copy_in_into(args[1] + at, &mut bytes[..count])
                            {
                                return error;
                            }
                            for &byte in &bytes[..count] {
                                crate::sbi::putchar(byte);
                            }
                            at += count;
                        }
                        args[2] as isize
                    } else {
                        if learning_core::checked_user_range(
                            args[1],
                            args[2],
                            TASKS[CURRENT].base,
                            TASKS[CURRENT].base + crate::task::APP_SIZE,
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
                }
                Entry::File(file) => {
                    if !file.lock().writable() {
                        return EBADF;
                    }
                    if args[2] == 0 {
                        return 0;
                    }
                    let Some(mem) = TASKS[CURRENT].memory.as_mut() else {
                        return ENOSYS;
                    };
                    if !mem.valid(args[1], args[2], false) {
                        return EFAULT;
                    }
                    let bytes = match mem.copy_in(args[1], args[2]) {
                        Ok(bytes) => bytes,
                        Err(error) => return error,
                    };
                    match file.lock().write(&bytes) {
                        Ok(count) => count as isize,
                        Err(error) => error,
                    }
                }
                Entry::Pipe(end) if end.direction() == Direction::Write => {
                    drop(end);
                    crate::pipe::write_current(args[0], args[1], args[2])
                }
                Entry::Pipe(_) | Entry::ConsoleIn => EBADF,
            }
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
            let Some(mem) = TASKS[CURRENT].memory.as_ref() else {
                return ENOSYS;
            };
            if !mem.valid(args[1], args[2], true) {
                return EFAULT;
            }
            let Some(entry) = TASKS[CURRENT].files.get(args[0]).and_then(Clone::clone) else {
                return EBADF;
            };
            match entry {
                Entry::ConsoleIn => {
                    let Some(mem) = TASKS[CURRENT].memory.as_mut() else {
                        return ENOSYS;
                    };
                    if args[2] == 0 {
                        return 0;
                    }
                    if !mem.valid(args[1], args[2], true) {
                        return EFAULT;
                    }
                    if let Err(error) = mem.prepare(args[1], args[2], true) {
                        return error.errno();
                    }
                    let byte = crate::sbi::call(2, 0, 0, 0);
                    if byte == usize::MAX {
                        return 0;
                    }
                    match mem.copy_out(args[1], &[byte as u8]) {
                        Ok(()) => 1,
                        Err(error) => error,
                    }
                }
                Entry::File(file) => {
                    if !file.lock().readable() {
                        return EBADF;
                    }
                    if args[2] == 0 {
                        return 0;
                    }
                    let Some(mem) = TASKS[CURRENT].memory.as_mut() else {
                        return ENOSYS;
                    };
                    if !mem.valid(args[1], args[2], true) {
                        return EFAULT;
                    }
                    let mut bytes = alloc::vec::Vec::new();
                    #[cfg(test_hooks)]
                    if crate::CASE == "T16" && crate::test_hooks::buffer() {
                        return ENOMEM;
                    }
                    if bytes.try_reserve_exact(args[2]).is_err() {
                        return ENOMEM;
                    }
                    bytes.resize(args[2], 0);
                    if let Err(error) = mem.prepare(args[1], args[2], true) {
                        return error.errno();
                    }
                    let count = match file.lock().read(&mut bytes) {
                        Ok(count) => count,
                        Err(error) => return error,
                    };
                    if let Err(error) = mem.copy_out(args[1], &bytes[..count]) {
                        return error;
                    }
                    count as isize
                }
                Entry::Pipe(end) if end.direction() == Direction::Read => {
                    drop(end);
                    if args[2] != 0 {
                        let Some(mem) = TASKS[CURRENT].memory.as_ref() else {
                            return ENOSYS;
                        };
                        if !mem.valid(args[1], args[2], true) {
                            return EFAULT;
                        }
                    }
                    crate::pipe::read_current(args[0], args[1], args[2])
                }
                Entry::Pipe(_) | Entry::ConsoleOut | Entry::ConsoleErr => EBADF,
            }
        }
        OPEN => {
            if args[1] > 27 {
                return EINVAL;
            }
            let Some(mem) = TASKS[CURRENT].memory.as_mut() else {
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
            TASKS[CURRENT].files[fd] =
                Some(Entry::File(alloc::sync::Arc::new(spin::Mutex::new(file))));
            fd as isize
        }
        CLOSE => {
            let Some(entry) = TASKS[CURRENT].files.get_mut(args[0]).and_then(Option::take) else {
                return EBADF;
            };
            if matches!(entry, Entry::File(_)) {
                crate::fs::sync();
            }
            drop(entry);
            0
        }
        PIPE => {
            let Some(first) = (3..16).find(|&fd| TASKS[CURRENT].files[fd].is_none()) else {
                return EMFILE;
            };
            let Some(second) = (first + 1..16).find(|&fd| TASKS[CURRENT].files[fd].is_none())
            else {
                return EMFILE;
            };
            let size = 2 * core::mem::size_of::<usize>();
            let Some(memory) = TASKS[CURRENT].memory.as_mut() else {
                return ENOSYS;
            };
            if !memory.valid(args[0], size, true) {
                return EFAULT;
            }
            if let Err(error) = memory.prepare(args[0], size, true) {
                return error.errno();
            }
            let (read_end, write_end) = match crate::pipe::create() {
                Ok(pair) => pair,
                Err(error) => return error,
            };
            #[cfg(pipe_probe)]
            if crate::pipe::fail_publish_current() {
                drop(read_end);
                drop(write_end);
                return ENOMEM;
            }
            let mut encoded = [0u8; 2 * core::mem::size_of::<usize>()];
            encoded[..core::mem::size_of::<usize>()].copy_from_slice(&first.to_le_bytes());
            encoded[core::mem::size_of::<usize>()..].copy_from_slice(&second.to_le_bytes());
            if let Err(error) = TASKS[CURRENT]
                .memory
                .as_mut()
                .unwrap()
                .copy_out(args[0], &encoded)
            {
                drop(read_end);
                drop(write_end);
                return error;
            }
            TASKS[CURRENT].files[first] = Some(Entry::Pipe(read_end));
            TASKS[CURRENT].files[second] = Some(Entry::Pipe(write_end));
            0
        }
        DUP2 => {
            if args[0] >= 16 || args[1] >= 16 {
                return EBADF;
            }
            let Some(source) = TASKS[CURRENT].files[args[0]].as_ref().cloned() else {
                return EBADF;
            };
            if args[0] == args[1] {
                return args[1] as isize;
            }
            TASKS[CURRENT].files[args[1]] = Some(source);
            args[1] as isize
        }
        #[cfg(pipe_probe)]
        1101 => crate::pipe::test_control(args[0]),
        SHUTDOWN => {
            if TASKS[CURRENT].pid != 1 {
                return -1;
            }
            crate::mm::kernel::assert_active();
            crate::println!(
                "[shutdown] kernel={:#x} resident={} frames={} active={}",
                crate::mm::kernel::current(),
                crate::mm::kernel::baseline(),
                crate::mm::frame_count(),
                (0..crate::task::MAX_TASKS)
                    .filter(|&i| !matches!(
                        TASKS[i].state,
                        crate::task::State::Free | crate::task::State::Zombie
                    ))
                    .count()
            );
            crate::fs::sync();
            crate::println!("RESULT {} session-complete", crate::CASE);
            crate::sbi::shutdown()
        }
        FORK => crate::task::fork_current(),
        WAITPID => crate::task::wait_current(args[0], args[1]),
        WAITPID_BLOCK => crate::task::wait_blocking(args[0], args[1]),
        #[cfg(test_hooks)]
        1100 => crate::test_hooks::control(args[0], args[1]),
        #[cfg(frame_audit)]
        1100 => crate::frame_audit::control(args[0], args[1]),
        EXEC => {
            let Some(mem) = TASKS[CURRENT].memory.as_mut() else {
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
        EXECV => {
            if args[1] == 0 || args[1] > 16 {
                return EINVAL;
            }
            let Some(memory) = TASKS[CURRENT].memory.as_mut() else {
                return ENOSYS;
            };
            let pointer_bytes = args[1] * core::mem::size_of::<usize>();
            if !memory.valid(args[0], pointer_bytes, false) {
                return EFAULT;
            }
            let mut encoded = [0u8; 16 * core::mem::size_of::<usize>()];
            if let Err(error) = memory.copy_in_into(args[0], &mut encoded[..pointer_bytes]) {
                return error;
            }
            let mut storage = [[0u8; 255]; 16];
            let mut values = [0usize; 16];
            for index in 0..args[1] {
                let start = index * core::mem::size_of::<usize>();
                values[index] = usize::from_le_bytes(
                    encoded[start..start + core::mem::size_of::<usize>()]
                        .try_into()
                        .unwrap(),
                );
                let mut length = 0usize;
                loop {
                    let Some(address) = values[index].checked_add(length) else {
                        return EFAULT;
                    };
                    let mut byte = [0u8; 1];
                    if let Err(error) = TASKS[CURRENT]
                        .memory
                        .as_mut()
                        .unwrap()
                        .copy_in_into(address, &mut byte)
                    {
                        return error;
                    }
                    if byte[0] == 0 {
                        break;
                    }
                    if length == 255 {
                        return EINVAL;
                    }
                    storage[index][length] = byte[0];
                    length += 1;
                }
            }
            let mut strings = [""; 16];
            for index in 0..args[1] {
                let mut length = 0;
                while length < 255 && storage[index][length] != 0 {
                    length += 1
                }
                let Ok(value) = core::str::from_utf8(&storage[index][..length]) else {
                    return EINVAL;
                };
                strings[index] = value;
            }
            crate::task::exec_current_args(&strings[..args[1]])
        }
        READDIR => {
            if args[2] > 64 {
                return EINVAL;
            }
            let Some(mem) = TASKS[CURRENT].memory.as_mut() else {
                return ENOSYS;
            };
            const SIZE: usize = core::mem::size_of::<FileInfo>();
            if !mem.valid(args[1], args[2] * SIZE, true) {
                return EFAULT;
            }
            if let Err(e) = mem.prepare(args[1], args[2] * SIZE, true) {
                return e.errno();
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
            if let Err(e) = TASKS[CURRENT]
                .memory
                .as_mut()
                .unwrap()
                .copy_out(args[1], &bytes[..count * SIZE])
            {
                return e;
            }
            count as isize
        }
        TASKINFO => {
            if args[2] > crate::task::MAX_TASKS {
                return EINVAL;
            }
            let Some(mem) = TASKS[CURRENT].memory.as_mut() else {
                return ENOSYS;
            };
            const SIZE: usize = core::mem::size_of::<TaskInfo>();
            if !mem.valid(args[1], args[2] * SIZE, true) {
                return EFAULT;
            }
            if let Err(e) = mem.prepare(args[1], args[2] * SIZE, true) {
                return e.errno();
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
            if let Err(e) = TASKS[CURRENT]
                .memory
                .as_mut()
                .unwrap()
                .copy_out(args[1], &bytes[..count * SIZE])
            {
                return e;
            }
            count as isize
        }
        MEMINFO => {
            let Some(mem) = TASKS[CURRENT].memory.as_mut() else {
                return ENOSYS;
            };
            if !mem.valid(args[0], core::mem::size_of::<MemoryInfo>(), true) {
                return EFAULT;
            }
            if let Err(e) = mem.prepare(args[0], core::mem::size_of::<MemoryInfo>(), true) {
                return e.errno();
            }
            let info = crate::mm::memory_info();
            let mut bytes = [0u8; 32];
            for (i, value) in [info.total, info.used, info.frames, info.max_tasks]
                .iter()
                .enumerate()
            {
                bytes[i * 8..i * 8 + 8].copy_from_slice(&value.to_le_bytes());
            }
            if let Err(e) = mem.copy_out(args[0], &bytes) {
                return e;
            }
            0
        }
        BRK => match TASKS[CURRENT].memory.as_mut() {
            Some(mem) => mem.brk(args[0]),
            None => ENOSYS,
        },
        VMSTAT => {
            let size = core::mem::size_of::<VmInfo>();
            if args[1] != size || args[2] != 1 {
                return EINVAL;
            }
            let Some(mem) = TASKS[CURRENT].memory.as_mut() else {
                return ENOSYS;
            };
            if let Err(e) = mem.prepare(args[0], size, true) {
                return e.errno();
            }
            let info = mem.vm_info();
            let bytes = core::slice::from_raw_parts(&info as *const _ as *const u8, size);
            if let Err(e) = mem.copy_out(args[0], bytes) {
                return e;
            }
            0
        }
        _ => ENOSYS,
    }
}
