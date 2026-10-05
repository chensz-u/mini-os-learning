#![no_std]
#![no_main]

use mini_user::*;

#[no_mangle]
pub extern "C" fn main(argc: usize, argv: usize) -> i32 {
    assert_eq!(argc, 2);
    assert_eq!(unsafe { arg(1, argc, argv) }, Some("argv-ok"));
    let mut bytes = [0u8; 4];
    assert_eq!(read(3, &mut bytes), 4);
    assert_eq!(&bytes, b"exec");
    println!("USER pipe exec fd=3 bytes=exec");
    41
}
