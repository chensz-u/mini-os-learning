#![no_std]
#![no_main]

use mini_user::*;

#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let fd = open(
        "gate-ran.txt",
        OPEN_WRITE_ONLY | OPEN_CREATE | OPEN_TRUNCATE,
    );
    if fd < 0 {
        return 60;
    }
    let result = write(fd as usize, b"started");
    close(fd as usize);
    if result != 7 {
        return 61;
    }
    println_to(2, format_args!("USER gateprobe started"));
    0
}
