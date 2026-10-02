#![no_std]
#![no_main]
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    unsafe {
        core::arch::asm!("ebreak");
    }
    mini_user::exit(99)
}
