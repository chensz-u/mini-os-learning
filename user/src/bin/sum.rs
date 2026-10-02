#![no_std]
#![no_main]
#[no_mangle]
pub extern "C" fn main(argc: usize, argv: usize) -> i32 {
    if argc != 3 {
        mini_user::println!("usage: sum <a> <b>");
        return 2;
    }
    let a = unsafe { mini_user::arg(1, argc, argv) }.and_then(|s| learning_core::parse_i64(s).ok());
    let b = unsafe { mini_user::arg(2, argc, argv) }.and_then(|s| learning_core::parse_i64(s).ok());
    let (Some(a), Some(b)) = (a, b) else {
        mini_user::println!("sum: invalid integer");
        return 2;
    };
    let Some(sum) = a.checked_add(b) else {
        mini_user::println!("sum: overflow");
        return 2;
    };
    mini_user::println!("sum={}", sum);
    0
}
