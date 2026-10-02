#![no_std]
#![no_main]
use mini_user::*;
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let mut info = [TaskInfo::default(); 8];
    let occupied = syscall(TASKINFO, [0, info.as_mut_ptr() as usize, 8]);
    assert!(occupied > 0 && occupied <= 8);
    let expected = 8 - occupied as usize;
    let mut children = [0usize; 8];
    let mut count = 0;
    loop {
        let pid = fork();
        if pid == 0 {
            return 42;
        }
        if pid < 0 {
            assert_eq!(pid, EAGAIN);
            break;
        }
        assert!(count < children.len());
        children[count] = pid as usize;
        count += 1;
    }
    assert_eq!(count, expected);
    for &pid in &children[..count] {
        loop {
            let r = syscall(WAITPID, [pid, 0, 0]);
            if r == EAGAIN {
                yield_now();
            } else {
                assert_eq!(r, EFAULT);
                break;
            }
        }
        let mut status = 0;
        assert_eq!(waitpid(pid, &mut status), pid as isize);
        assert_eq!(status, 42);
    }
    let pid = fork();
    assert!(pid >= 0);
    if pid == 0 {
        return 43;
    }
    let mut status = 0;
    assert_eq!(waitpid(pid as usize, &mut status), pid);
    assert_eq!(status, 43);
    let mut fds = [0usize; 13];
    let initial = open("note.txt", 512 | 2);
    assert!(initial >= 3);
    assert_eq!(close(initial as usize), 0);
    for fd in &mut fds {
        let result = open("note.txt", 0);
        assert!(result >= 3);
        *fd = result as usize;
    }
    assert_eq!(open("note.txt", 0), EMFILE);
    assert_eq!(close(fds[6]), 0);
    assert_eq!(open("note.txt", 0), fds[6] as isize);
    for fd in fds {
        assert_eq!(close(fd), 0);
    }
    assert_eq!(syscall(WRITE, [1, 0, 65537]), EINVAL);
    println!("USER capacity tasks=8 fork=-11 reaped={} reuse=ok fds=13 exhausted=-24 reuse=ok console=-22",count);
    0
}
