#![no_std]
#![no_main]
use mini_user::*;
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let unknown = syscall(9999, [0; 3]);
    let invalid = syscall(WRITE, [1, 0, 10]);
    let overflow = syscall(WRITE, [1, usize::MAX - 3, 8]);
    println!(
        "USER badsys unknown={} invalid={} overflow={}",
        unknown, invalid, overflow
    );
    assert_eq!(unknown, ENOSYS);
    assert_eq!(invalid, EFAULT);
    assert_eq!(overflow, EFAULT);
    0
}
