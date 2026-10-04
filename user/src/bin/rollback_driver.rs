#![no_std]
#![no_main]
use core::fmt::Write;
use mini_user::*;
struct Text {
    bytes: [u8; 128],
    len: usize,
}
impl core::fmt::Write for Text {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let end = self.len + s.len();
        self.bytes[self.len..end].copy_from_slice(s.as_bytes());
        self.len = end;
        Ok(())
    }
}
fn info() -> MemoryInfo {
    let mut m = MemoryInfo::default();
    assert_eq!(syscall(MEMINFO, [&mut m as *mut _ as usize, 0, 0]), 0);
    m
}
fn single_task() {
    let mut t = [TaskInfo::default(); 8];
    assert_eq!(syscall(TASKINFO, [0, t.as_mut_ptr() as usize, 8]), 1);
    assert_eq!(t[0].pid, getpid() as usize);
    assert_eq!(t[0].parent, 0);
    assert_eq!(t[0].state, TASK_RUNNING);
}
fn worker(config: &str, op: &str, point: isize, n: usize, repeat: usize) -> i32 {
    let program = if config == "small" {
        "rollback_small"
    } else {
        "rollback_large"
    };
    let mut text = Text {
        bytes: [0; 128],
        len: 0,
    };
    write!(&mut text, "{} {} {} {} {}", program, op, point, n, repeat).unwrap();
    let command = core::str::from_utf8(&text.bytes[..text.len]).unwrap();
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        let result = exec(command);
        panic!("rollback worker exec returned {}", result);
    }
    let mut status = -999;
    assert_eq!(waitpid(child as usize, &mut status), child);
    assert_eq!(waitpid(child as usize, &mut status), ECHILD);
    status
}
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let limit: usize = option_env!("MINI_OS_FRAME_LIMIT")
        .unwrap_or("0")
        .parse()
        .unwrap();
    let repeats: usize = option_env!("MINI_OS_FRAME_REPEATS")
        .unwrap_or("2")
        .parse()
        .unwrap();
    assert!(limit <= 256 && (1..=2).contains(&repeats));
    let fd = open("rollback-data.txt", 512 | 1024 | 2);
    assert_eq!(fd, 3);
    assert_eq!(write(3, b"abcdef"), 6);
    assert_eq!(close(3), 0);
    // Warm both complete binaries and all successful recovery paths, not just names.
    for program in ["rollback_small", "rollback_large"] {
        let fd = open(program, 0);
        assert_eq!(fd, 3);
        let mut block = [0; 512];
        loop {
            let n = read(3, &mut block);
            assert!(n >= 0);
            if n == 0 {
                break;
            }
        }
        assert_eq!(close(3), 0);
    }
    let mut counts = [[0usize; 2]; 2];
    for (c, config) in ["small", "large"].iter().enumerate() {
        for (o, op) in ["fork", "exec"].iter().enumerate() {
            let status = worker(config, op, -1, 0, 0);
            assert!((101..=356).contains(&status));
            counts[c][o] = (status - 100) as usize;
            println!(
                "USER rollback sample config={} op={} attempts={}",
                config, op, counts[c][o]
            );
        }
    }
    for o in 0..2 {
        assert!(counts[0][o] < counts[1][o]);
    }
    single_task();
    let before = info();
    println!(
        "USER rollback baseline frames={} heap={} tasks=1",
        before.frames, before.used
    );
    println!("USER rollback plan repeats={} limit={}", repeats, limit);
    for (c, config) in ["small", "large"].iter().enumerate() {
        for (o, op) in ["fork", "exec"].iter().enumerate() {
            let n = counts[c][o];
            let end = if limit == 0 {
                n
            } else {
                core::cmp::min(n, limit)
            };
            for repeat in 0..repeats {
                for slot in 0..=end {
                    let point = if slot == end { n } else { slot };
                    println!(
                        "USER rollback start config={} op={} pass={} point={} n={}",
                        config, op, repeat, point, n
                    );
                    assert_eq!(worker(config, op, point as isize, n, repeat), 74);
                    single_task();
                    let after = info();
                    assert_eq!(after.frames, before.frames);
                    assert_eq!(after.used, before.used);
                    println!("USER rollback end config={} op={} pass={} point={} status=74 frames={} heap={} tasks=1", config, op, repeat, point, after.frames, after.used);
                }
            }
        }
    }
    println!("USER rollback complete");
    0
}
