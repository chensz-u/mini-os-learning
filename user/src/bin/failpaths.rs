#![no_std]
#![no_main]
use mini_user::*;
const TEST_CONTROL: usize = 1100;
fn snapshot() -> MemoryInfo {
    let mut info = MemoryInfo::default();
    assert_eq!(syscall(MEMINFO, [&mut info as *mut _ as usize, 0, 0]), 0);
    info
}
fn same(before: MemoryInfo) {
    let after = snapshot();
    assert_eq!(after.frames, before.frames);
    assert_eq!(after.used, before.used);
}
fn inject(kind: usize, after: usize) {
    assert_eq!(syscall(TEST_CONTROL, [kind, after, 0]), 0);
}
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let fd = open("injection.txt", 512 | 1024 | 2);
    assert!(fd >= 3);
    assert_eq!(write(fd as usize, b"abcdef"), 6);
    assert_eq!(close(fd as usize), 0);
    let fd = open("injection.txt", 2) as usize;
    let mut byte = [0];
    // Account for the bounded lazy block cache before comparing actual heap.
    let program = open("exec_child", 0);
    assert!(program >= 3);
    let mut warm = [0u8; 512];
    while read(program as usize, &mut warm) > 0 {}
    assert_eq!(close(program as usize), 0);
    unsafe {
        (0x7fc000 as *mut usize).write_volatile(55);
    }
    let before = snapshot();
    // Fail beyond the new root/MMIO page tables, after allocating user pages.
    for point in [0, 4, 8] {
        inject(1, point);
        assert_eq!(fork(), ENOMEM);
        same(before);
        assert_eq!(unsafe { (0x7fc000 as *const usize).read_volatile() }, 55);
        inject(1, point);
        assert_eq!(exec("exec_child"), ENOMEM);
        same(before);
    }
    inject(2, 0);
    assert_eq!(read(fd, &mut byte), ENOMEM);
    same(before);
    assert_eq!(read(fd, &mut byte), 1);
    assert_eq!(byte[0], b'a');
    inject(2, 0);
    assert_eq!(write(fd, b"X"), ENOMEM);
    same(before);
    assert_eq!(read(fd, &mut byte), 1);
    assert_eq!(byte[0], b'b');
    assert_eq!(close(fd), 0);
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        assert_eq!(exec("exec_child"), 0);
        return 99;
    }
    let mut status = 0;
    assert_eq!(waitpid(child as usize, &mut status), child);
    assert_eq!(status, 23);
    println!("USER failpaths fork=ENOMEM exec=ENOMEM buffer=ENOMEM pages=restored heap=restored old_memory=ok fd_offset=ok retry=ok");
    0
}
