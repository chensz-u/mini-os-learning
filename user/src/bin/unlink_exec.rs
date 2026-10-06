#![no_std]
#![no_main]
use mini_user::*;
#[path = "../unlink_test_support.rs"]
mod support;
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    assert_eq!(support::probe(3, 3), 1);
    support::byte(3, b'b');
    assert_eq!(write(3, b"!"), EBADF);
    support::event(
        "exec-child",
        support::probe(0, 3),
        support::probe(1, 3),
        support::probe(2, 3),
    );
    64
}
