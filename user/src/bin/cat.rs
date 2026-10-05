#![no_std]
#![no_main]

use mini_user::*;

fn copy_stream(input: usize) -> i32 {
    let mut buffer = [0u8; 512];
    loop {
        let count = read(input, &mut buffer);
        if count == 0 {
            return 0;
        }
        if count < 0 {
            println_to(2, format_args!("cat: read failed={}", count));
            return 1;
        }
        if let Err(error) = write_all(1, &buffer[..count as usize]) {
            println_to(2, format_args!("cat: write failed={}", error.errno));
            return 1;
        }
    }
}

#[no_mangle]
pub extern "C" fn main(argc: usize, argv: usize) -> i32 {
    match argc {
        1 => copy_stream(0),
        2 => {
            let Some(name) = (unsafe { arg(1, argc, argv) }) else {
                return 2;
            };
            let fd = open(name, OPEN_READ_ONLY);
            if fd < 0 {
                println_to(2, format_args!("cat: open failed={}", fd));
                return 1;
            }
            let result = copy_stream(fd as usize);
            close(fd as usize);
            result
        }
        _ => {
            println_to(2, format_args!("usage: cat [file]"));
            2
        }
    }
}
