#![no_std]
use core::{
    arch::asm,
    fmt::{self, Write},
};
pub use mini_abi::*;
#[cfg(reg_entry)]
mod register_entry;
pub mod vm_support;
#[cfg(reg_entry)]
core::arch::global_asm!(include_str!("register_entry.S"));

pub fn syscall(id: usize, args: [usize; 3]) -> isize {
    let result: isize;
    unsafe {
        asm!("ecall", inlateout("a0") args[0] => result,
        in("a1") args[1], in("a2") args[2], in("a7") id, options(nostack));
    }
    result
}
pub fn write(fd: usize, bytes: &[u8]) -> isize {
    syscall(WRITE, [fd, bytes.as_ptr() as usize, bytes.len()])
}
pub fn yield_now() {
    syscall(YIELD, [0; 3]);
}
pub fn exit(code: i32) -> ! {
    syscall(EXIT, [code as usize, 0, 0]);
    loop {
        core::hint::spin_loop();
    }
}
pub fn getpid() -> isize {
    syscall(GETPID, [0; 3])
}
pub fn fork() -> isize {
    syscall(FORK, [0; 3])
}
pub fn exec(command: &str) -> isize {
    syscall(EXEC, [command.as_ptr() as usize, command.len(), 0])
}
pub fn brk(address: usize) -> isize {
    syscall(BRK, [address, 0, 0])
}
pub fn sbrk(increment: isize) -> isize {
    let old = brk(0);
    if old < 0 {
        return old;
    }
    let next = if increment >= 0 {
        (old as usize).checked_add(increment as usize)
    } else {
        (old as usize).checked_sub(increment.unsigned_abs())
    };
    let Some(next) = next else {
        return EINVAL;
    };
    // Zero is BRK's query selector, never an adjustment destination.
    if next == 0 {
        return EINVAL;
    }
    let result = brk(next);
    if result < 0 {
        result
    } else if result as usize == next {
        old
    } else {
        EINVAL
    }
}
pub fn vmstat() -> VmInfo {
    let mut info = VmInfo::default();
    assert_eq!(
        syscall(
            VMSTAT,
            [
                &mut info as *mut _ as usize,
                core::mem::size_of::<VmInfo>(),
                1
            ]
        ),
        0
    );
    assert_eq!(info.version, 1);
    info
}
pub fn waitpid(pid: usize, status: &mut i32) -> isize {
    let result = syscall(WAITPID_BLOCK, [pid, status as *mut i32 as usize, 0]);
    if result != ENOSYS {
        return result;
    }
    // New applications can still run against an older kernel.
    loop {
        let r = syscall(WAITPID, [pid, status as *mut i32 as usize, 0]);
        if r != EAGAIN {
            return r;
        }
        yield_now();
    }
}
pub unsafe fn arg<'a>(index: usize, argc: usize, argv: usize) -> Option<&'a str> {
    if index >= argc {
        return None;
    }
    let pointer = (argv as *const usize).add(index).read() as *const u8;
    let mut len = 0;
    while len < 256 && pointer.add(len).read() != 0 {
        len += 1;
    }
    core::str::from_utf8(core::slice::from_raw_parts(pointer, len)).ok()
}
pub fn print(args: fmt::Arguments) {
    struct Buffer {
        data: [u8; 512],
        len: usize,
    }
    impl Write for Buffer {
        fn write_str(&mut self, s: &str) -> fmt::Result {
            let count = core::cmp::min(s.len(), 512 - self.len);
            self.data[self.len..self.len + count].copy_from_slice(&s.as_bytes()[..count]);
            self.len += count;
            if count < s.len() {
                Err(fmt::Error)
            } else {
                Ok(())
            }
        }
    }
    let mut buffer = Buffer {
        data: [0; 512],
        len: 0,
    };
    let _ = buffer.write_fmt(args);
    let _ = write(1, &buffer.data[..buffer.len]);
}
pub fn read(fd: usize, bytes: &mut [u8]) -> isize {
    syscall(READ, [fd, bytes.as_mut_ptr() as usize, bytes.len()])
}
pub fn open(name: &str, flags: usize) -> isize {
    syscall(OPEN, [name.as_ptr() as usize, name.len(), flags])
}
pub fn close(fd: usize) -> isize {
    syscall(CLOSE, [fd, 0, 0])
}
#[macro_export]
macro_rules! print { ($($a:tt)*) => { $crate::print(format_args!($($a)*)) }; }
#[macro_export]
macro_rules! println { () => { $crate::print!("\n") }; ($($a:tt)*) => { $crate::print(format_args!("{}\n", format_args!($($a)*))) }; }
#[no_mangle]
#[link_section = ".text.entry"]
#[cfg(not(reg_entry))]
pub extern "C" fn _start(argc: usize, argv: usize) -> ! {
    extern "C" {
        fn main(argc: usize, argv: usize) -> i32;
    }
    exit(unsafe { main(argc, argv) });
}
#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    println!("USER PANIC: {}", info);
    exit(101)
}
