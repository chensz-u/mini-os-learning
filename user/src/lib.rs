#![no_std]
use core::{
    arch::asm,
    fmt::{self, Write},
};
pub use mini_abi::*;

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
struct Console;
impl Write for Console {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        if write(1, s.as_bytes()) == s.len() as isize {
            Ok(())
        } else {
            Err(fmt::Error)
        }
    }
}
pub fn print(args: fmt::Arguments) {
    let _ = Console.write_fmt(args);
}
#[macro_export]
macro_rules! print { ($($a:tt)*) => { $crate::print(format_args!($($a)*)) }; }
#[macro_export]
macro_rules! println { () => { $crate::print!("\n") }; ($($a:tt)*) => { $crate::print(format_args!("{}\n", format_args!($($a)*))) }; }
#[no_mangle]
#[link_section = ".text.entry"]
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
