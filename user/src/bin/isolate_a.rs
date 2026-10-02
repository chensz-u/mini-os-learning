#![no_std]
#![no_main]
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    unsafe {
        (0x7fc000 as *mut usize).write_volatile(111);
    }
    for _ in 0..5 {
        mini_user::yield_now();
    }
    let n = unsafe { (0x7fc000 as *const usize).read_volatile() };
    mini_user::println!("USER isolate_a value={}", n);
    assert_eq!(n, 111);
    0
}
