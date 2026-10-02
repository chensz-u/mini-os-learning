#![no_std]
#![no_main]
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    unsafe {
        (0x400ffe as *mut u8).write_volatile(b'X');
        (0x400fff as *mut u8).write_volatile(b'X');
        (0x7fcfff as *mut u8).write_volatile(b'O');
        (0x7fd000 as *mut u8).write_volatile(b'K');
    }
    let valid = mini_user::syscall(mini_user::WRITE, [1, 0x7fcfff, 2]);
    assert_eq!(valid, 2);
    let invalid = mini_user::syscall(mini_user::WRITE, [1, 0x400ffe, 4]);
    mini_user::println!("\nUSER cross-page valid={} invalid={}", valid, invalid);
    assert_eq!(invalid, mini_user::EFAULT);
    unsafe {
        (0x80200000 as *const usize).read_volatile();
    }
    0
}
