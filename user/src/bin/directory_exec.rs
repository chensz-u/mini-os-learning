#![no_std]
#![no_main]
use mini_user::*;
#[path = "../directory_test_support.rs"]
mod support;
use support::*;
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    cwd("/dp/sub");
    assert_eq!(current(), identity("/dp/sub"));
    event("exec-child", current(), 73);
    73
}
