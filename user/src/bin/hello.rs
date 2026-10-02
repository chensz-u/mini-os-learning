#![no_std]
#![no_main]
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    mini_user::println!("Hello from mini-os!");
    mini_user::println!("USER hello sum={}", 10 + 20);
    7
}
