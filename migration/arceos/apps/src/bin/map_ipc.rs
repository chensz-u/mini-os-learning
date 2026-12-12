#![no_std]
#![no_main]
use mini_user::*;

const PAGE: usize = 4096;
const RW: usize = PROT_READ | PROT_WRITE;
const PRIVATE: usize = MAP_PRIVATE | MAP_ANONYMOUS;

fn map(pages: usize, flags: usize) -> usize {
    let p = mmap(pages * PAGE, RW, flags, usize::MAX, 0);
    assert!(p > 0, "map flags={} error={}", flags, p);
    p as usize
}

fn store(address: usize, value: u8) {
    unsafe { (address as *mut u8).write_volatile(value) }
}

fn load(address: usize) -> u8 {
    unsafe { (address as *const u8).read_volatile() }
}

fn tasks() -> ([TaskInfo; 8], usize) {
    let mut info = [TaskInfo::default(); 8];
    let n = syscall(TASKINFO, [0, info.as_mut_ptr() as usize, info.len()]);
    assert!(n > 0 && n <= 8);
    (info, n as usize)
}

fn zombie(child: usize) -> usize {
    for _ in 0..4096 {
        let (all, n) = tasks();
        if all[..n]
            .iter()
            .any(|p| p.pid == child && p.state == TASK_ZOMBIE && p.parent == getpid() as usize)
        {
            return n;
        }
        yield_now();
    }
    panic!("child {} did not exit", child)
}

fn wait(child: usize, expected: i32) {
    let mut status = 101;
    assert_eq!(waitpid(child, &mut status), child as isize);
    assert_eq!(status, expected);
    assert_eq!(waitpid(child, &mut status), ECHILD);
}

fn retirement() {
    const PAGES: usize = 64;
    let base = map(1, PRIVATE);
    store(base, 11);
    assert_eq!(tasks().1, 1);
    let initial = vmstat();
    let mut pids = [0; 3];
    for (i, pid) in pids.iter_mut().enumerate() {
        let child = fork();
        if child == 0 {
            let region = map(PAGES, PRIVATE);
            for index in 0..PAGES {
                store(region + index * PAGE, (index + 1) as u8);
            }
            let live = vmstat();
            println!(
                "USER ipc touched pid={} pages={} data={} tables={}",
                getpid(),
                PAGES,
                live.global_data_frames,
                live.global_table_frames
            );
            if i == 1 {
                assert_eq!(unsafe { mprotect(region, PAGE, PROT_READ) }, 0);
                store(region, 92);
                panic!("write to read-only page returned")
            }
            exit(51 + i as i32);
        }
        assert!(child > 0);
        *pid = child as usize;
        let count = zombie(*pid);
        assert_eq!(count, i + 2);
        let retired = vmstat();
        println!(
            "USER ipc zombie pid={} tasks={} data={}/{} tables={}/{}",
            child,
            count,
            initial.global_data_frames,
            retired.global_data_frames,
            initial.global_table_frames,
            retired.global_table_frames
        );
        assert_eq!(retired.global_table_frames, initial.global_table_frames);
        assert_eq!(retired.global_data_frames, initial.global_data_frames);
    }
    let before = vmstat();
    store(base, 12);
    let after = vmstat();
    assert_eq!(load(base), 12);
    if after.fork_mode == 0 {
        assert_eq!(after.cow_reuses, before.cow_reuses + 1);
        assert_eq!(after.cow_copies, before.cow_copies);
    }
    assert_eq!(syscall(WAITPID_BLOCK, [pids[0], 0, 0]), EFAULT);
    assert_eq!(zombie(pids[0]), 4);
    wait(pids[2], 53);
    wait(pids[0], 51);
    wait(pids[1], -11);
    assert_eq!(tasks().1, 1);
    assert_eq!(unsafe { munmap(base, PAGE) }, 0);
    println!(
        "USER ipc retired count=3 bad-status=-14 tasks=1 copies={} reused={}",
        after.cow_copies - before.cow_copies,
        after.cow_reuses - before.cow_reuses
    );
}

#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    retirement();
    0
}
