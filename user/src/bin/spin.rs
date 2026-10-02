#![no_std]
#![no_main]
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    mini_user::println!("USER spin start");
    let mut n = 0usize;
    loop {
        n = n.wrapping_add(1);
        unsafe {
            core::arch::asm!("", in("t3") n);
        }
    }
}
