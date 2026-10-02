#![no_std]
#![no_main]
#[no_mangle]
pub extern "C" fn main(argc: usize, argv: usize) -> i32 {
    if argc != 3 {
        mini_user::println!("usage: writefile <file> <text>");
        return 2;
    }
    let Some(name) = (unsafe { mini_user::arg(1, argc, argv) }) else {
        return 2;
    };
    let Some(text) = (unsafe { mini_user::arg(2, argc, argv) }) else {
        return 2;
    };
    let fd = mini_user::open(name, 1 | 512 | 1024);
    if fd < 0 {
        mini_user::println!("writefile: open failed={}", fd);
        return 1;
    }
    let result = mini_user::write(fd as usize, text.as_bytes());
    mini_user::close(fd as usize);
    if result != text.len() as isize {
        mini_user::println!("writefile: write failed={}", result);
        return 1;
    }
    mini_user::println!("[writefile] {} bytes={}", name, result);
    0
}
