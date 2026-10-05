#![no_std]
#![no_main]

use mini_user::*;

#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let mut buffer = [0u8; 512];
    loop {
        let count = read(0, &mut buffer);
        if count == 0 {
            return 0;
        }
        if count < 0 {
            println_to(2, format_args!("upper: read failed={}", count));
            return 1;
        }
        for byte in &mut buffer[..count as usize] {
            if byte.is_ascii_lowercase() {
                *byte = byte.to_ascii_uppercase();
            }
        }
        if let Err(error) = write_all(1, &buffer[..count as usize]) {
            println_to(2, format_args!("upper: write failed={}", error.errno));
            return 1;
        }
    }
}
