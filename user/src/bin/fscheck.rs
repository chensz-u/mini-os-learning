#![no_std]
#![no_main]
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    use mini_user::*;
    assert_eq!(syscall(WRITE, [1, 0, 65537]), EINVAL);
    assert_eq!(syscall(1001, [0, 0, 1]), EFAULT);
    assert_eq!(syscall(1002, [0, 0, 1]), EFAULT);
    assert_eq!(syscall(1003, [0, 0, 0]), EFAULT);
    assert_eq!(
        syscall(READDIR, [0, 0x800000 - core::mem::size_of::<FileInfo>(), 2]),
        EFAULT
    );
    assert_eq!(
        syscall(
            TASKINFO,
            [0, 0x800000 - core::mem::size_of::<TaskInfo>(), 2]
        ),
        EFAULT
    );
    assert_eq!(syscall(READDIR, [0, 0, 65]), EINVAL);
    assert_eq!(syscall(TASKINFO, [0, 0, 9]), EINVAL);
    let mut info = MemoryInfo::default();
    assert_eq!(
        syscall(MEMINFO, [&mut info as *mut MemoryInfo as usize, 0, 0]),
        0
    );
    assert!(info.total >= info.used && info.frames > 0 && info.max_tasks == 8);
    let mut files = [FileInfo::default(); 64];
    let n = syscall(READDIR, [0, files.as_mut_ptr() as usize, 64]);
    assert!(n > 0 && n <= 64);
    assert!(files[..n as usize].iter().any(|f| f.name[..5] == *b"shell"));
    let mut tasks = [TaskInfo::default(); 8];
    let n = syscall(TASKINFO, [0, tasks.as_mut_ptr() as usize, 8]);
    assert!(n >= 2 && n <= 8);
    assert!(tasks[..n as usize]
        .iter()
        .any(|t| t.pid == getpid() as usize && t.state == TASK_RUNNING));
    println!("USER info buffers=-14 bounds=-22 directory=ok tasks=ok memory=ok console=-22");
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
