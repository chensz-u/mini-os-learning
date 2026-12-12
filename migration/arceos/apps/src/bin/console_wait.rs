#![no_std]
#![no_main]
use mini_user::*;

fn wait_for_readers(pids: &[usize]) {
    for _ in 0..256 {
        let mut tasks = [TaskInfo::default(); 8];
        let n = syscall(TASKINFO, [0, tasks.as_mut_ptr() as usize, 8]);
        assert!(n > 0 && n <= 8);
        if pids.iter().all(|pid| {
            tasks[..n as usize]
                .iter()
                .any(|t| t.pid == *pid && t.state == TASK_WAITING)
        }) {
            return;
        }
        yield_now();
    }
    panic!("console readers did not block");
}

fn reap(which: usize) -> (usize, i32) {
    let mut status = -1;
    let pid = waitpid(which, &mut status);
    assert!(pid > 0);
    (pid as usize, status)
}

#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let mut byte = [0; 1];
    assert_eq!(read(0, &mut byte), 0);
    assert_eq!(read_wait(0, &mut []), 0);
    assert_eq!(dup2(0, 7), 7);
    let mut readers = [0usize; 2];
    for slot in &mut readers {
        let pid = fork();
        assert!(pid >= 0);
        if pid == 0 {
            assert_eq!(read_wait(7, &mut byte), 1);
            exit(i32::from(byte[0]));
        }
        *slot = pid as usize;
    }
    wait_for_readers(&readers);
    println!("USER tty waiting both={}+{} send=A", readers[0], readers[1]);
    let (first, value) = reap(usize::MAX);
    assert!(readers.contains(&first));
    assert_eq!(value, 65);
    let remaining = if first == readers[0] {
        readers[1]
    } else {
        readers[0]
    };
    wait_for_readers(&[remaining]);
    println!(
        "USER tty first={} value=65 remaining={} send=B",
        first, remaining
    );
    assert_eq!(reap(remaining), (remaining, 66));
    assert_eq!(close(7), 0);
    assert_eq!(read_wait(7, &mut byte), EBADF);
    println!("USER tty second={} value=66 closed=-9 send=pair", remaining);
    assert_eq!(read_wait(0, &mut byte), 1);
    assert_eq!(byte[0], b'Z');
    assert_eq!(syscall(READ_WAIT, [0, usize::MAX, 1]), EFAULT);
    assert_eq!(read_wait(0, &mut byte), 1);
    assert_eq!(byte[0], b'!');
    assert_eq!(read(0, &mut byte), 0);
    println!("USER tty pair=Z! retry=-14 empty=0 send=burst");
    let mut buf = [0u8; 37];
    let mut total = 0;
    let mut checksum = 0usize;
    while total < 1024 {
        let n = read_wait(0, &mut buf);
        assert!(n > 0 && n as usize <= buf.len());
        for &b in &buf[..n as usize] {
            assert_eq!(b, b'a' + (total % 26) as u8);
            total += 1;
            checksum += usize::from(b);
        }
    }
    assert_eq!(total, 1024);
    let mut ends = [0; 2];
    assert_eq!(pipe(&mut ends), 0);
    assert_eq!(write(ends[1], b"p"), 1);
    assert_eq!(close(ends[1]), 0);
    assert_eq!(read_wait(ends[0], &mut byte), 1);
    assert_eq!(byte, [b'p']);
    assert_eq!(read_wait(ends[0], &mut byte), 0);
    assert_eq!(close(ends[0]), 0);
    println!(
        "USER tty burst bytes={} checksum={} pipe-eof=0",
        total, checksum
    );
    0
}
