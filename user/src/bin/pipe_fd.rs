#![no_std]
#![no_main]

use mini_user::*;

fn byte(fd: usize, expected: u8) {
    let mut value = [0];
    assert_eq!(read(fd, &mut value), 1);
    assert_eq!(value[0], expected);
}

#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let fd = open("pipe-fd.txt", OPEN_WRITE_ONLY | OPEN_CREATE | OPEN_TRUNCATE);
    assert_eq!(fd, 3);
    assert_eq!(write(fd as usize, b"abc"), 3);
    assert_eq!(close(fd as usize), 0);

    let first = open("pipe-fd.txt", OPEN_READ_ONLY);
    let second = open("pipe-fd.txt", OPEN_READ_ONLY);
    assert_eq!((first, second), (3, 4));
    byte(first as usize, b'a');
    assert_eq!(dup2(first as usize, 6), 6);
    byte(6, b'b');
    byte(first as usize, b'c');
    byte(second as usize, b'a');
    assert_eq!(dup2(second as usize, 4), 4);
    assert_eq!(dup2(99, 4), EBADF);
    byte(second as usize, b'b');
    assert_eq!(dup2(second as usize, 0), 0);
    byte(0, b'c');
    assert_eq!(close(0), 0);
    assert_eq!(read(0, &mut [0]), EBADF);
    assert_eq!(read(99, &mut []), EBADF);
    assert_eq!(write(99, &[]), EBADF);
    assert_eq!(read(second as usize, &mut []), 0);
    assert_eq!(close(first as usize), 0);
    assert_eq!(close(second as usize), 0);
    assert_eq!(close(6), 0);

    let mut ends = [0usize; 2];
    assert_eq!(pipe(&mut ends), 0);
    assert_eq!((ends[0], ends[1]), (3, 4));
    assert_eq!(read(ends[1], &mut []), EBADF);
    assert_eq!(write(ends[0], &[]), EBADF);
    assert_eq!(dup2(ends[0], 5), 5);
    assert_eq!(close(ends[0]), 0);
    assert_eq!(write_all(ends[1], b"q"), Ok(()));
    byte(5, b'q');
    assert_eq!(close(5), 0);
    assert_eq!(write(ends[1], b"x"), EPIPE);
    assert_eq!(close(ends[1]), 0);

    assert_eq!(dup2(1, 1), 1);
    assert_eq!(dup2(99, 1), EBADF);
    assert_eq!(close(1), 0);
    assert_eq!(write(1, b"x"), EBADF);
    assert_eq!(dup2(2, 1), 1);
    println!("USER pipe fd dup2 shared-offset standard-close eof=ok epipe=ok");
    0
}
