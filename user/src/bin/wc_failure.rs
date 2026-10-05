#![no_std]
#![no_main]

use mini_user::*;

const WC_FILE_LIMIT: usize = 1024 * 1024;

#[derive(Clone, Copy)]
enum Stdout {
    Inherit,
    Closed,
    Fd(usize),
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

fn write_file(name: &str, bytes: &[u8]) {
    let fd = open(name, OPEN_CREATE | OPEN_TRUNCATE | OPEN_WRITE_ONLY);
    assert!(fd >= 0);
    assert_eq!(write_all(fd as usize, bytes), Ok(()));
    assert_eq!(close(fd as usize), 0);
}

fn fill_to_file_limit() {
    let fd = open(
        "wc-limit.txt",
        OPEN_CREATE | OPEN_TRUNCATE | OPEN_WRITE_ONLY,
    );
    assert!(fd >= 0);
    let block = [b'x'; 4096];
    for _ in 0..(WC_FILE_LIMIT / block.len()) {
        assert_eq!(write_all(fd as usize, &block), Ok(()));
    }
    assert_eq!(close(fd as usize), 0);
}

fn spawn_wc(input: usize, stdout: Stdout, extras: [usize; 3], gate: [usize; 2]) -> usize {
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        close(gate[1]);
        let mut token = [0u8; 1];
        if read(gate[0], &mut token) != 1 || token[0] != 1 {
            exit(120);
        }
        close(gate[0]);
        if dup2(input, 0) < 0 {
            exit(121);
        }
        match stdout {
            Stdout::Inherit => {}
            Stdout::Closed => {
                close(1);
            }
            Stdout::Fd(fd) => {
                if dup2(fd, 1) < 0 {
                    exit(122);
                }
            }
        }
        close(input);
        if let Stdout::Fd(fd) = stdout {
            close(fd);
        }
        for fd in extras {
            if fd != usize::MAX {
                close(fd);
            }
        }
        let result = execv(&["wc"]);
        exit(if result < 0 { 123 } else { 124 });
    }
    child as usize
}

fn begin(case: &str, child: usize, gate_write: usize, expected_status: i32, errno: isize) {
    println!(
        "USER wc probe begin case={} pid={} expected_status={} expected_errno={}",
        case, child, expected_status, errno
    );
    assert_eq!(write_all(gate_write, &[1]), Ok(()));
    assert_eq!(close(gate_write), 0);
}

fn finish(case: &str, child: usize, expected_status: i32, errno: isize) -> i32 {
    let mut status = -1;
    assert_eq!(waitpid(child, &mut status), child as isize);
    println!(
        "USER wc probe end case={} pid={} status={} expected_status={} expected_errno={}",
        case, child, status, expected_status, errno
    );
    status
}

fn regular_input() -> usize {
    let fd = open("wc-input.txt", OPEN_READ_ONLY);
    assert!(fd >= 3);
    fd as usize
}

fn run_inherited_stdout() -> i32 {
    let input = regular_input();
    let mut gate = [0usize; 2];
    assert_eq!(pipe(&mut gate), 0);
    let child = spawn_wc(input, Stdout::Inherit, [usize::MAX; 3], gate);
    assert_eq!(close(gate[0]), 0);
    assert_eq!(close(input), 0);
    begin("success", child, gate[1], 0, 0);
    finish("success", child, 0, 0)
}

fn run_closed_stdout() -> i32 {
    let input = regular_input();
    let mut gate = [0usize; 2];
    assert_eq!(pipe(&mut gate), 0);
    let child = spawn_wc(input, Stdout::Closed, [usize::MAX; 3], gate);
    assert_eq!(close(gate[0]), 0);
    assert_eq!(close(input), 0);
    begin("closed", child, gate[1], 1, EBADF);
    finish("closed", child, 1, EBADF)
}

fn run_wrong_direction_stdout() -> i32 {
    let input = regular_input();
    let mut wrong = [0usize; 2];
    assert_eq!(pipe(&mut wrong), 0);
    let mut gate = [0usize; 2];
    assert_eq!(pipe(&mut gate), 0);
    let child = spawn_wc(
        input,
        Stdout::Fd(wrong[0]),
        [wrong[0], wrong[1], usize::MAX],
        gate,
    );
    assert_eq!(close(gate[0]), 0);
    assert_eq!(close(input), 0);
    assert_eq!(close(wrong[0]), 0);
    assert_eq!(close(wrong[1]), 0);
    begin("wrong-direction", child, gate[1], 1, EBADF);
    finish("wrong-direction", child, 1, EBADF)
}

fn run_epipe_stdout() -> i32 {
    let mut input = [0usize; 2];
    let mut output = [0usize; 2];
    let mut gate = [0usize; 2];
    assert_eq!(pipe(&mut input), 0);
    assert_eq!(pipe(&mut output), 0);
    assert_eq!(pipe(&mut gate), 0);
    let child = spawn_wc(
        input[0],
        Stdout::Fd(output[1]),
        [input[1], output[0], usize::MAX],
        gate,
    );
    assert_eq!(close(gate[0]), 0);
    assert_eq!(close(input[0]), 0);
    assert_eq!(close(output[0]), 0);
    assert_eq!(close(output[1]), 0);
    assert_eq!(write_all(input[1], b"abc\n123"), Ok(()));
    begin("epipe", child, gate[1], 1, EPIPE);
    assert_eq!(close(input[1]), 0);
    finish("epipe", child, 1, EPIPE)
}

fn run_enospc_stdout() -> i32 {
    let input = regular_input();
    let output = open("wc-limit.txt", OPEN_WRITE_ONLY | OPEN_APPEND);
    assert!(output >= 3);
    let mut gate = [0usize; 2];
    assert_eq!(pipe(&mut gate), 0);
    let child = spawn_wc(input, Stdout::Fd(output as usize), [usize::MAX; 3], gate);
    assert_eq!(close(gate[0]), 0);
    assert_eq!(close(input), 0);
    assert_eq!(close(output as usize), 0);
    begin("enospc", child, gate[1], 1, ENOSPC);
    finish("enospc", child, 1, ENOSPC)
}

#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    warm("wc");
    write_file("wc-input.txt", b"abc\n123");
    fill_to_file_limit();

    let success = run_inherited_stdout();
    let closed = run_closed_stdout();
    let wrong = run_wrong_direction_stdout();
    let epipe = run_epipe_stdout();
    let enospc = run_enospc_stdout();
    println!(
        "USER wc probe results success={} closed={} wrong-direction={} epipe={} enospc={}",
        success, closed, wrong, epipe, enospc
    );
    0
}
