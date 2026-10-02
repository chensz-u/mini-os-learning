#![no_std]
#![no_main]
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let child = mini_user::fork();
    assert!(child >= 0);
    if child > 0 {
        mini_user::println!("USER orphan parent exiting");
        return 0;
    }
    let mut status = 0;
    assert_eq!(mini_user::waitpid(usize::MAX, &mut status), -10);
    mini_user::println!("USER orphan child no-self-parent");
    0
}
