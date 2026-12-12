#![no_std]

//! Single-threaded MiniOS process ABI for the ArceOS migration programs.
use core::arch::asm;
pub use mini_abi::{ECHILD, TASK_WAITING, TaskInfo, VmInfo};

fn syscall(number: usize, arguments: [usize; 3]) -> isize {
    let result: isize;
    unsafe {
        asm!("ecall", in("a7") number, inlateout("a0") arguments[0] => result,
            in("a1") arguments[1], in("a2") arguments[2], options(nostack));
    }
    result
}

/// # Safety
/// A successful call writes one VmInfo into the specified user region.
pub unsafe fn vmstat_raw(address: *mut u8, size: usize, version: usize) -> isize {
    syscall(mini_abi::VMSTAT, [address as usize, size, version])
}

pub fn vmstat() -> Result<VmInfo, isize> {
    let mut info = VmInfo::default();
    let result = unsafe {
        vmstat_raw(
            (&mut info as *mut VmInfo).cast(),
            core::mem::size_of::<VmInfo>(),
            1,
        )
    };
    if result < 0 { Err(result) } else { Ok(info) }
}

pub fn brk(address: usize) -> isize {
    syscall(mini_abi::BRK, [address, 0, 0])
}

pub fn sbrk(increment: isize) -> isize {
    let old = brk(0);
    if old < 0 {
        return old;
    }
    let Some(next) = (old as usize).checked_add_signed(increment) else {
        return mini_abi::EINVAL;
    };
    if next == 0 {
        return mini_abi::EINVAL;
    }
    let result = brk(next);
    if result < 0 {
        result
    } else if result as usize == next {
        old
    } else {
        mini_abi::EINVAL
    }
}

/// The kernel copies four bytes without requiring natural alignment.
/// # Safety
/// The caller must own a writable four-byte region for the syscall duration.
pub unsafe fn waitpid_unaligned(pid: isize, status: *mut u8) -> isize {
    syscall(mini_abi::WAITPID_BLOCK, [pid as usize, status as usize, 0])
}

pub fn getpid() -> isize {
    syscall(mini_abi::GETPID, [0; 3])
}
pub fn fork() -> isize {
    syscall(mini_abi::FORK, [0; 3])
}
pub fn yield_now() {
    syscall(mini_abi::YIELD, [0; 3]);
}
pub fn waitpid(pid: isize, status: &mut i32) -> isize {
    syscall(
        mini_abi::WAITPID_BLOCK,
        [pid as usize, status as *mut i32 as usize, 0],
    )
}
pub fn taskinfo(buffer: &mut [TaskInfo]) -> isize {
    syscall(
        mini_abi::TASKINFO,
        [0, buffer.as_mut_ptr() as usize, buffer.len()],
    )
}
pub fn exit(status: i32) -> ! {
    syscall(mini_abi::EXIT, [status as usize, 0, 0]);
    loop {
        core::hint::spin_loop();
    }
}
