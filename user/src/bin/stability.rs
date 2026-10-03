#![no_std]
#![no_main]
use mini_user::*;
fn snapshot() -> MemoryInfo {
    let mut info = MemoryInfo::default();
    assert_eq!(syscall(MEMINFO, [&mut info as *mut _ as usize, 0, 0]), 0);
    info
}
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let rounds: usize = option_env!("MINI_OS_ROUNDS")
        .unwrap_or("1000")
        .parse()
        .unwrap();
    let initial = snapshot();
    for round in 1..=rounds {
        unsafe {
            (0x7fc000 as *mut usize).write_volatile(55);
        }
        let child = fork();
        assert!(child > 0 || child == 0);
        if child == 0 {
            assert_eq!(unsafe { (0x7fc000 as *const usize).read_volatile() }, 55);
            unsafe {
                (0x7fc000 as *mut usize).write_volatile(99);
            }
            assert_eq!(exec("exec_child"), 0);
            return 99;
        }
        let mut status = 0;
        assert_eq!(waitpid(child as usize, &mut status), child);
        assert_eq!(status, 23);
        assert_eq!(unsafe { (0x7fc000 as *const usize).read_volatile() }, 55);
        assert_eq!(
            syscall(WAITPID, [child as usize, &mut status as *mut _ as usize, 0]),
            ECHILD
        );
        let current = snapshot();
        assert_eq!(current.frames, initial.frames);
        assert_eq!(current.used, initial.used);
        let mut tasks = [TaskInfo::default(); 8];
        assert_eq!(syscall(TASKINFO, [0, tasks.as_mut_ptr() as usize, 8]), 1);
        if round % 100 == 0 {
            println!("USER stability round={} frames={} heap_used={} baseline_frames={} baseline_heap={}", round, current.frames, current.used, initial.frames, initial.used);
        }
    }
    println!(
        "USER stability rounds={} memory=independent slots=reused heap=stable",
        rounds
    );
    0
}
