#![no_std]
#![no_main]
use mini_user::*;
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let mut byte = [0];
    assert_eq!(read(3, &mut byte), 1);
    assert_eq!(byte[0], b'b');
    assert_eq!(write(3, b"X"), EBADF);
    println!("USER fd exec fd=3 byte=b write=-9 exit=24");
    // Exit deliberately retains fd3; exit_current must drop this reference.
    24
}
