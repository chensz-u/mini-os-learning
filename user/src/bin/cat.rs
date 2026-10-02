#![no_std]
#![no_main]
#[no_mangle]
pub extern "C" fn main(argc: usize, argv: usize) -> i32 {
    if argc != 2 {
        mini_user::println!("usage: cat <file>");
        return 2;
    }
    let Some(name) = (unsafe { mini_user::arg(1, argc, argv) }) else {
        return 2;
    };
    let fd = mini_user::open(name, 0);
    if fd < 0 {
        mini_user::println!("cat: open failed={}", fd);
        return 1;
    }
    let mut buffer = [0u8; 256];
    loop {
        let n = mini_user::read(fd as usize, &mut buffer);
        if n == 0 {
            break;
        }
        if n < 0 {
            mini_user::close(fd as usize);
            return 1;
        }
        mini_user::print!(
            "[cat] {}",
            core::str::from_utf8(&buffer[..n as usize]).unwrap_or("<binary>")
        );
    }
    mini_user::println!();
    mini_user::close(fd as usize);
    0
}
