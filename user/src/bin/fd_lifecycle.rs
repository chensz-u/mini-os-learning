#![no_std]
#![no_main]
use mini_user::*;
fn info() -> MemoryInfo {
    let mut value = MemoryInfo::default();
    assert_eq!(syscall(MEMINFO, [&mut value as *mut _ as usize, 0, 0]), 0);
    value
}
fn tasks() -> ([TaskInfo; 8], usize) {
    let mut entries = [TaskInfo::default(); 8];
    let count = syscall(TASKINFO, [0, entries.as_mut_ptr() as usize, 8]);
    assert!(count > 0 && count <= 8);
    (entries, count as usize)
}
fn parent_waiting(parent: usize) {
    for _ in 0..64 {
        let (entries, count) = tasks();
        if entries[..count]
            .iter()
            .any(|e| e.pid == parent && e.state == TASK_WAITING)
        {
            return;
        }
        yield_now();
    }
    panic!("fd phase parent-close: parent not Waiting in 64 polls");
}
fn read_byte(fd: usize, expected: u8) {
    let mut byte = [0];
    assert_eq!(read(fd, &mut byte), 1);
    assert_eq!(byte[0], expected);
}
fn opened() -> usize {
    let fd = open("fd-data.txt", 0);
    assert_eq!(fd, 3);
    fd as usize
}
fn reap(child: isize, expected: i32) {
    let mut status = 999;
    assert_eq!(waitpid(child as usize, &mut status), child);
    assert_eq!(status, expected);
    assert_eq!(waitpid(child as usize, &mut status), ECHILD);
}
fn exec_phase() {
    let fd = opened();
    read_byte(fd, b'a');
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        let error = exec("fd_exec_check");
        panic!("fd phase exec: returned {}", error);
    }
    reap(child, 24);
    read_byte(fd, b'c');
    assert_eq!(close(fd), 0);
}
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let rounds: usize = option_env!("MINI_OS_FD_ROUNDS")
        .unwrap_or("8")
        .parse()
        .unwrap();
    assert!((1..=64).contains(&rounds));
    let fd = open("fd-data.txt", 512 | 1024 | 2);
    assert_eq!(fd, 3);
    assert_eq!(syscall(WRITE, [fd as usize, usize::MAX, 0]), 0);
    assert_eq!(syscall(WRITE, [fd as usize, usize::MAX, 1]), EFAULT);
    assert_eq!(write(fd as usize, b"abcdef"), 6);
    assert_eq!(close(fd as usize), 0);
    // Warm a real successful exec and all its program blocks before the baseline.
    exec_phase();
    let program = open("fd_exec_check", 0);
    assert_eq!(program, 3);
    assert_eq!(syscall(WRITE, [program as usize, usize::MAX, 0]), EBADF);
    let mut bytes = [0u8; 512];
    loop {
        let n = read(program as usize, &mut bytes);
        assert!(n >= 0);
        if n == 0 {
            break;
        }
    }
    assert_eq!(close(program as usize), 0);
    let baseline = info();
    println!(
        "USER fd baseline frames={} heap={}",
        baseline.frames, baseline.used
    );
    for round in 0..rounds {
        println!("USER fd phase shared round={}", round);
        let fd = opened();
        read_byte(fd, b'a');
        let child = fork();
        assert!(child >= 0);
        if child == 0 {
            read_byte(fd, b'b');
            exit(21); // No explicit close: parent must retain its reference.
        }
        reap(child, 21);
        read_byte(fd, b'c');
        assert_eq!(close(fd), 0);
        println!("USER fd shared bytes=abc exit=21 implicit-close=ok");

        println!("USER fd phase independent round={}", round);
        let first = opened();
        let second = open("fd-data.txt", 0);
        assert_eq!(second, 4);
        read_byte(first, b'a');
        read_byte(second as usize, b'a');
        read_byte(first, b'b');
        read_byte(second as usize, b'b');
        assert_eq!(close(first), 0);
        assert_eq!(close(second as usize), 0);
        println!("USER fd independent bytes=ab/ab");

        println!("USER fd phase parent-close round={}", round);
        let fd = opened();
        read_byte(fd, b'a');
        let parent = getpid() as usize;
        let child = fork();
        assert!(child >= 0);
        if child == 0 {
            parent_waiting(parent);
            read_byte(fd, b'b'); // Parent has closed/reused the same number.
            assert_eq!(close(fd), 0);
            assert_eq!(read(fd, &mut [0]), EBADF);
            exit(22);
        }
        assert_eq!(close(fd), 0);
        assert_eq!(read(fd, &mut [0]), EBADF);
        let replacement = opened();
        read_byte(replacement, b'a');
        reap(child, 22);
        read_byte(replacement, b'b');
        assert_eq!(close(replacement), 0);
        println!("USER fd parent-close old=b reused=ab closed=-9 exit=22");

        println!("USER fd phase child-close round={}", round);
        let fd = opened();
        read_byte(fd, b'a');
        let child = fork();
        assert!(child >= 0);
        if child == 0 {
            read_byte(fd, b'b');
            assert_eq!(close(fd), 0);
            assert_eq!(read(fd, &mut [0]), EBADF);
            let replacement = opened();
            read_byte(replacement, b'a');
            assert_eq!(close(replacement), 0);
            exit(23);
        }
        reap(child, 23);
        read_byte(fd, b'c');
        assert_eq!(close(fd), 0);
        println!("USER fd child-close parent=c reused=a closed=-9 exit=23");

        println!("USER fd phase exec round={}", round);
        exec_phase();
        println!("USER fd exec-parent byte=c exit=24");
        let fd = opened();
        read_byte(fd, b'a');
        let child = fork();
        assert!(child >= 0);
        if child == 0 {
            assert_eq!(exec("fd-missing"), ENOENT);
            read_byte(fd, b'b');
            assert_eq!(write(fd, b"X"), EBADF);
            exit(25);
        }
        reap(child, 25);
        read_byte(fd, b'c');
        assert_eq!(close(fd), 0);
        println!("USER fd exec-failed=-2 child=b parent=c write=-9 exit=25");

        println!("USER fd phase orphan round={}", round);
        let fd = opened();
        read_byte(fd, b'a');
        let supervisor = getpid() as usize;
        let middle = fork();
        assert!(middle >= 0);
        if middle == 0 {
            parent_waiting(supervisor); // Supervisor closed its fd before waiting.
            let grandchild = fork();
            assert!(grandchild >= 0);
            if grandchild != 0 {
                exit(31);
            }
            let own_pid = getpid() as usize;
            let mut orphan = false;
            for _ in 0..64 {
                let (entries, count) = tasks();
                if entries[..count]
                    .iter()
                    .any(|e| e.pid == own_pid && e.parent == 0)
                {
                    orphan = true;
                    break;
                }
                yield_now();
            }
            assert!(orphan, "fd phase orphan: parent alive after 64 polls");
            read_byte(fd, b'b');
            assert_eq!(write(fd, b"X"), EBADF);
            println!("USER fd orphan parent=0 byte=b write=-9 exit=32");
            exit(32); // Final child-owned reference released automatically.
        }
        assert_eq!(close(fd), 0);
        reap(middle, 31);
        let mut alone = false;
        for _ in 0..64 {
            if tasks().1 == 1 {
                alone = true;
                break;
            }
            yield_now();
        }
        assert!(alone, "fd phase orphan: descendants remain after 64 polls");
        let after = info();
        assert_eq!(after.frames, baseline.frames);
        assert_eq!(after.used, baseline.used);
        assert_eq!(waitpid(usize::MAX, &mut 0), ECHILD);
        println!(
            "USER fd round={} tasks=1 frames={} heap={} restored=ok",
            round, after.frames, after.used
        );
    }
    println!("USER fd lifecycle rounds={} complete", rounds);
    0
}
