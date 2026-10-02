#![no_std]
#![no_main]
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    mini_user::println!("USER exec child exit=23");
    23
}
