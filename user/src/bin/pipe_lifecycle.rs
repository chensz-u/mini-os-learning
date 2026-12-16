#![no_std]
#![no_main]

use mini_user::*;

const ROUNDS: usize = 100;
const PIPE_CAPACITY: usize = 1024;
const WAIT_LIMIT: usize = 128;

fn snapshot() -> MemoryInfo {
    let mut info = MemoryInfo::default();
    assert_eq!(syscall(MEMINFO, [&mut info as *mut _ as usize, 0, 0]), 0);
    info
}

fn active_pipes() -> usize {
    let count = syscall(1101, [2, 0, 0]);
    assert!(count >= 0);
    count as usize
}

fn active_tasks() -> usize {
    let mut tasks = [TaskInfo::default(); 8];
    let count = syscall(TASKINFO, [0, tasks.as_mut_ptr() as usize, 8]);
    assert!(count > 0 && count <= 8);
    count as usize
}

fn task_is_waiting(pid: usize) -> bool {
    let mut tasks = [TaskInfo::default(); 8];
    let count = syscall(TASKINFO, [0, tasks.as_mut_ptr() as usize, 8]);
    assert!(count > 0 && count <= 8);
    tasks[..count as usize]
        .iter()
        .any(|task| task.pid == pid && task.state == TASK_WAITING)
}

fn wait_until_waiting(pid: usize, round: usize, kind: &str) {
    for _ in 0..WAIT_LIMIT {
        if task_is_waiting(pid) {
            return;
        }
        yield_now();
    }
    panic!(
        "pipe lifecycle round={} kind={} pid={} did not enter Waiting",
        round, kind, pid
    );
}

fn warm(name: &str) {
    let fd = open(name, OPEN_READ_ONLY);
    assert!(fd >= 0);
    let mut bytes = [0u8; 512];
    loop {
        let count = read(fd as usize, &mut bytes);
        assert!(count >= 0);
        if count == 0 {
            break;
        }
    }
    assert_eq!(close(fd as usize), 0);
}

fn reap(child: usize, expected: i32) {
    let mut status = -1;
    assert_eq!(waitpid(child, &mut status), child as isize);
    assert_eq!(status, expected);
}

fn exec_success(round: usize) {
    let mut ends = [0usize; 2];
    assert_eq!(pipe(&mut ends), 0);
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        close(ends[1]);
        let result = execv(&["pipe_exec_check", "argv-ok"]);
        panic!("execv returned {}", result);
    }
    assert_eq!(close(ends[0]), 0);
    assert_eq!(write_all(ends[1], b"exec"), Ok(()));
    assert_eq!(close(ends[1]), 0);
    reap(child as usize, 41);
    assert_eq!(active_pipes(), 0);
    println!(
        "USER pipe lifecycle event round={} kind=exec-success pid={} status=41",
        round, child
    );
}

fn exec_failure_retains_fd(round: usize) {
    let mut ends = [0usize; 2];
    assert_eq!(pipe(&mut ends), 0);
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        close(ends[1]);
        assert_eq!(exec("does-not-exist"), ENOENT);
        let mut byte = [0];
        assert_eq!(read(ends[0], &mut byte), 1);
        assert_eq!(byte[0], b'f');
        exit(43);
    }
    assert_eq!(close(ends[0]), 0);
    assert_eq!(write_all(ends[1], b"f"), Ok(()));
    assert_eq!(close(ends[1]), 0);
    reap(child as usize, 43);
    assert_eq!(active_pipes(), 0);
    println!(
        "USER pipe lifecycle event round={} kind=exec-failure pid={} status=43 errno=-2 fd=retained",
        round, child
    );
}

fn dup2_fork_retains_endpoint(round: usize) {
    let mut ends = [0usize; 2];
    assert_eq!(pipe(&mut ends), 0);
    assert_eq!(dup2(ends[1], 5), 5);
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        assert_eq!(close(ends[0]), 0);
        assert_eq!(close(ends[1]), 0);
        assert_eq!(write_all(5, b"d"), Ok(()));
        assert_eq!(close(5), 0);
        exit(56);
    }
    assert_eq!(close(ends[1]), 0);
    assert_eq!(close(5), 0);
    let mut byte = [0];
    assert_eq!(read(ends[0], &mut byte), 1);
    assert_eq!(byte[0], b'd');
    assert_eq!(close(ends[0]), 0);
    reap(child as usize, 56);
    assert_eq!(active_pipes(), 0);
    println!(
        "USER pipe lifecycle event round={} kind=dup2-retained pid={} byte=100 status=56",
        round, child
    );
}

fn dup2_replacement_and_reuse(round: usize) {
    let mut retained = [0usize; 2];
    let mut replaced = [0usize; 2];
    assert_eq!(pipe(&mut retained), 0);
    assert_eq!(retained, [3, 4]);
    assert_eq!(pipe(&mut replaced), 0);
    assert_eq!(replaced, [5, 6]);
    let filled = [0x5a; PIPE_CAPACITY];
    assert_eq!(write_all(replaced[1], &filled), Ok(()));
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        assert_eq!(close(retained[0]), 0);
        assert_eq!(close(retained[1]), 0);
        assert_eq!(close(replaced[0]), 0);
        let result = write(replaced[1], b"x");
        println!(
            "USER pipe close-wake resumed round={} kind=dup2 pid={} result={}",
            round,
            getpid(),
            result
        );
        assert_eq!(result, EPIPE);
        assert_eq!(close(replaced[1]), 0);
        exit(57);
    }
    assert_eq!(close(replaced[1]), 0);
    wait_until_waiting(child as usize, round, "dup2-replacement");
    println!(
        "USER pipe close-wake waiting round={} kind=dup2 pid={}",
        round, child
    );
    println!(
        "USER pipe close-wake close round={} kind=dup2 pid={} endpoint=last-reader action=dup2 source=3 target=5",
        round, child
    );
    assert_eq!(dup2(retained[0], replaced[0]), replaced[0] as isize);
    assert_eq!(close(retained[0]), 0);
    assert_eq!(write_all(retained[1], b"r"), Ok(()));
    let mut byte = [0];
    assert_eq!(read(replaced[0], &mut byte), 1);
    assert_eq!(byte[0], b'r');
    assert_eq!(close(replaced[0]), 0);
    assert_eq!(close(retained[1]), 0);
    reap(child as usize, 57);
    assert_eq!(active_pipes(), 0);

    let mut reused = [0usize; 2];
    assert_eq!(pipe(&mut reused), 0);
    assert_eq!(reused, [3, 4]);
    assert_eq!(close(reused[0]), 0);
    assert_eq!(close(reused[1]), 0);
    assert_eq!(active_pipes(), 0);
    println!(
        "USER pipe lifecycle event round={} kind=dup2-replacement pid={} epipe=-32 byte=114 reused=3/4 status=57",
        round,
        child
    );
}

fn buffered_eof(round: usize) {
    let mut ends = [0usize; 2];
    assert_eq!(pipe(&mut ends), 0);
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        assert_eq!(close(ends[1]), 0);
        let mut bytes = [0u8; 4];
        assert_eq!(read(ends[0], &mut bytes), 3);
        assert_eq!(&bytes[..3], b"abc");
        assert_eq!(read(ends[0], &mut bytes), 0);
        assert_eq!(close(ends[0]), 0);
        exit(0);
    }
    assert_eq!(close(ends[0]), 0);
    assert_eq!(write_all(ends[1], b"abc"), Ok(()));
    assert_eq!(close(ends[1]), 0);
    reap(child as usize, 0);
    assert_eq!(active_pipes(), 0);
    println!(
        "USER pipe lifecycle event round={} kind=buffered-eof pid={} bytes=abc status=0",
        round, child
    );
}

fn closed_reader_epipe(round: usize) {
    let mut ends = [0usize; 2];
    assert_eq!(pipe(&mut ends), 0);
    assert_eq!(syscall(WRITE, [ends[0], usize::MAX, 0]), EBADF);
    assert_eq!(syscall(WRITE, [ends[1], usize::MAX, 1]), EFAULT);
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        assert_eq!(close(ends[0]), 0);
        assert_eq!(close(ends[1]), 0);
        exit(0);
    }
    assert_eq!(close(ends[0]), 0);
    reap(child as usize, 0);
    assert_eq!(syscall(WRITE, [ends[1], usize::MAX, 0]), 0);
    assert_eq!(write(ends[1], b"x"), EPIPE);
    assert_eq!(close(ends[1]), 0);
    assert_eq!(active_pipes(), 0);
    println!(
        "USER pipe lifecycle event round={} kind=closed-reader-epipe pid={} result=-32 status=0",
        round, child
    );
}

fn reader_close_wakes_eof(round: usize) {
    let mut ends = [0usize; 2];
    assert_eq!(pipe(&mut ends), 0);
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        assert_eq!(close(ends[1]), 0);
        let mut byte = [0];
        let result = read(ends[0], &mut byte);
        println!(
            "USER pipe close-wake resumed round={} kind=reader pid={} result={}",
            round,
            getpid(),
            result
        );
        assert_eq!(result, 0);
        assert_eq!(close(ends[0]), 0);
        exit(0);
    }
    assert_eq!(close(ends[0]), 0);
    wait_until_waiting(child as usize, round, "reader-close-eof");
    println!(
        "USER pipe close-wake waiting round={} kind=reader pid={}",
        round, child
    );
    println!(
        "USER pipe close-wake close round={} kind=reader pid={} endpoint=last-writer",
        round, child
    );
    assert_eq!(close(ends[1]), 0);
    yield_now();
    reap(child as usize, 0);
    assert_eq!(active_pipes(), 0);
    println!(
        "USER pipe lifecycle event round={} kind=reader-close-eof pid={} result=0 status=0",
        round, child
    );
}

fn writer_close_wakes_epipe(round: usize) {
    let mut ends = [0usize; 2];
    assert_eq!(pipe(&mut ends), 0);
    let filled = [0x5a; PIPE_CAPACITY];
    assert_eq!(write_all(ends[1], &filled), Ok(()));
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        assert_eq!(close(ends[0]), 0);
        let result = write(ends[1], b"x");
        println!(
            "USER pipe close-wake resumed round={} kind=writer pid={} result={}",
            round,
            getpid(),
            result
        );
        assert_eq!(result, EPIPE);
        assert_eq!(close(ends[1]), 0);
        exit(55);
    }
    assert_eq!(close(ends[1]), 0);
    wait_until_waiting(child as usize, round, "writer-close-epipe");
    println!(
        "USER pipe close-wake waiting round={} kind=writer pid={}",
        round, child
    );
    println!(
        "USER pipe close-wake close round={} kind=writer pid={} endpoint=last-reader",
        round, child
    );
    assert_eq!(close(ends[0]), 0);
    yield_now();
    reap(child as usize, 55);
    assert_eq!(active_pipes(), 0);
    println!(
        "USER pipe lifecycle event round={} kind=writer-close-epipe pid={} result=-32 status=55",
        round, child
    );
}

fn fault_owner_exit_wakes_reader(round: usize) {
    let mut ends = [0usize; 2];
    let mut gate = [0usize; 2];
    assert_eq!(pipe(&mut ends), 0);
    assert_eq!(pipe(&mut gate), 0);

    let reader = fork();
    assert!(reader >= 0);
    if reader == 0 {
        assert_eq!(close(ends[1]), 0);
        assert_eq!(close(gate[0]), 0);
        assert_eq!(close(gate[1]), 0);
        let mut byte = [0];
        let result = read(ends[0], &mut byte);
        println!(
            "USER pipe close-wake resumed round={} kind=fault-owner pid={} result={}",
            round,
            getpid(),
            result
        );
        assert_eq!(result, 0);
        assert_eq!(close(ends[0]), 0);
        exit(0);
    }
    assert_eq!(close(ends[0]), 0);
    wait_until_waiting(reader as usize, round, "fault-owner-eof");
    println!(
        "USER pipe close-wake waiting round={} kind=fault-owner pid={}",
        round, reader
    );

    let owner = fork();
    assert!(owner >= 0);
    if owner == 0 {
        assert_eq!(close(gate[1]), 0);
        let mut permit = [0];
        if read(gate[0], &mut permit) != 1 || permit[0] != 1 {
            exit(70);
        }
        assert_eq!(close(gate[0]), 0);
        let result = exec("fault");
        exit(if result < 0 { 71 } else { 72 });
    }
    assert_eq!(close(gate[0]), 0);
    assert_eq!(close(ends[1]), 0);
    println!(
        "USER pipe close-wake owner-start round={} reader={} owner={}",
        round, reader, owner
    );
    assert_eq!(write_all(gate[1], &[1]), Ok(()));
    assert_eq!(close(gate[1]), 0);
    reap(owner as usize, -11);
    reap(reader as usize, 0);
    assert_eq!(active_pipes(), 0);
    println!(
        "USER pipe lifecycle event round={} kind=fault-owner-eof reader={} owner={} result=0 reader-status=0 owner-status=-11",
        round, reader, owner
    );
}

#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    warm("pipe_exec_check");
    warm("fault");
    let baseline = snapshot();
    let task_baseline = active_tasks();
    assert_eq!(task_baseline, 1);
    println!(
        "USER pipe lifecycle baseline frames={} heap={}",
        baseline.frames, baseline.used
    );
    println!("USER pipe lifecycle rounds={}", ROUNDS);

    for round in 1..=ROUNDS {
        assert_eq!(active_pipes(), 0);
        println!("USER pipe lifecycle round={} begin", round);
        exec_success(round);
        exec_failure_retains_fd(round);
        dup2_fork_retains_endpoint(round);
        dup2_replacement_and_reuse(round);
        buffered_eof(round);
        closed_reader_epipe(round);
        reader_close_wakes_eof(round);
        writer_close_wakes_epipe(round);
        fault_owner_exit_wakes_reader(round);

        assert_eq!(active_pipes(), 0);
        assert_eq!(active_tasks(), task_baseline);
        let current = snapshot();
        assert_eq!(current.frames, baseline.frames);
        assert_eq!(current.used, baseline.used);
        println!(
            "USER pipe lifecycle round={} tasks={} pipes=0 frames={} heap={} restored=ok",
            round, task_baseline, current.frames, current.used
        );
    }

    println!(
        "USER pipe lifecycle complete rounds={} frames={} heap={}",
        ROUNDS, baseline.frames, baseline.used
    );
    0
}
