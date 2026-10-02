#![no_std]
#![no_main]
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    use mini_user::*;
    let missing = open("missing.txt", 0);
    let mut buf = [0u8; 8];
    let badfd = read(999, &mut buf);
    let fd = open("note.txt", 0);
    assert!(fd >= 3);
    let pointer = syscall(READ, [fd as usize, 0, 8]);
    let mode = write(fd as usize, b"wrong");
    assert_eq!(missing, ENOENT);
    assert_eq!(badfd, EBADF);
    assert_eq!(pointer, EFAULT);
    assert_eq!(mode, EBADF);
    assert_eq!(close(fd as usize), 0);
    assert_eq!(close(fd as usize), EBADF);
    println!(
        "USER fscheck missing={} badfd={} pointer={} mode={}",
        missing, badfd, pointer, mode
    );
    0
}
