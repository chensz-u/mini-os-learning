#![no_std]
#![no_main]
use mini_user::*;
#[path = "../register_probe.rs"]
mod probe;
#[no_mangle]
pub extern "C" fn main(argc: usize, _: usize) -> i32 {
    assert_eq!(argc, 1);
    assert_eq!(probe::check(GETPID, [123, 456, 789]), getpid());
    println!("USER regs exec preserved=31 return=pid exit=43");
    43
}
