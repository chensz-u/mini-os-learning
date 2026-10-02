#![no_std]
#![no_main]
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    for i in 1..=3 {
        mini_user::println!("A{}", i);
        mini_user::yield_now();
    }
    0
}
