#![no_std]
#![no_main]
use mini_user::*;
const BLOCK: usize = 1004;
const CONTROL: usize = 1100;
fn wait(pid: usize, status: &mut i32) -> isize {
    syscall(BLOCK, [pid, status as *mut _ as usize, 0])
}
fn delay(n: usize) {
    for _ in 0..n {
        yield_now();
    }
}
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let mut status = 0;
    let mut baseline = MemoryInfo::default();
    assert_eq!(
        syscall(MEMINFO, [&mut baseline as *mut _ as usize, 0, 0]),
        0
    );
    assert_eq!(wait(usize::MAX, &mut status), ECHILD);
    let early = fork();
    assert!(early >= 0);
    if early == 0 {
        return 31;
    }
    delay(3);
    assert_eq!(wait(early as usize, &mut status), early);
    assert_eq!(status, 31);
    println!("USER wait pre-exited=31 no-child=-10");
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        delay(5);
        return 32;
    }
    assert_eq!(syscall(BLOCK, [child as usize, 0, 0]), EFAULT);
    assert_eq!(
        syscall(WAITPID, [child as usize, &mut status as *mut _ as usize, 0]),
        EAGAIN
    );
    assert_eq!(wait(child as usize, &mut status), child);
    assert_eq!(status, 32);
    println!("USER wait blocked-once=32 legacy=-11 bad-pointer=-14");
    let first = fork();
    assert!(first >= 0);
    if first == 0 {
        delay(20);
        return 41;
    }
    let second = fork();
    assert!(second >= 0);
    if second == 0 {
        delay(3);
        return 42;
    }
    let parent = getpid() as usize;
    let peer = fork();
    assert!(peer >= 0);
    if peer == 0 {
        let mut saw_wait = false;
        for _ in 0..8 {
            let mut entries = [TaskInfo::default(); 8];
            let count = syscall(TASKINFO, [0, entries.as_mut_ptr() as usize, 8]);
            assert!(count > 0);
            saw_wait |= entries[..count as usize]
                .iter()
                .any(|e| e.pid == parent && e.state == 4);
            yield_now();
        }
        assert!(saw_wait);
        println!("USER wait peer-progress waiting-parent=observed");
        return 43;
    }
    assert_eq!(wait(first as usize, &mut status), first);
    assert_eq!(status, 41);
    assert_eq!(wait(second as usize, &mut status), second);
    assert_eq!(status, 42);
    assert_eq!(wait(usize::MAX, &mut status), peer);
    assert_eq!(status, 43);
    println!("USER wait multiple=41,42,43 specified=ok any=ok");
    let any = fork();
    assert!(any >= 0);
    if any == 0 {
        delay(4);
        return 45;
    }
    assert_eq!(wait(usize::MAX, &mut status), any);
    assert_eq!(status, 45);
    println!("USER wait blocked-any=45");
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        delay(4);
        return 51;
    }
    assert_eq!(syscall(CONTROL, [3, 0, 0]), 0);
    assert_eq!(wait(child as usize, &mut status), EFAULT);
    assert_eq!(wait(child as usize, &mut status), child);
    assert_eq!(status, 51);
    println!("USER wait late-write=-14 zombie-retained=51");
    let intermediate = fork();
    assert!(intermediate >= 0);
    if intermediate == 0 {
        let orphan = fork();
        assert!(orphan >= 0);
        if orphan != 0 {
            delay(3);
            return 61;
        }
        let descendant = fork();
        assert!(descendant >= 0);
        if descendant == 0 {
            delay(8);
            return 71;
        }
        assert_eq!(wait(descendant as usize, &mut status), descendant);
        assert_eq!(status, 71);
        let mut entries = [TaskInfo::default(); 8];
        let count = syscall(TASKINFO, [0, entries.as_mut_ptr() as usize, 8]);
        assert!(count > 0);
        assert!(entries[..count as usize]
            .iter()
            .any(|e| e.pid == getpid() as usize && e.parent == 0));
        assert_eq!(wait(usize::MAX, &mut status), ECHILD);
        println!("USER wait parent-first waiting-orphan=ok descendant=71");
        return 0;
    }
    assert_eq!(wait(intermediate as usize, &mut status), intermediate);
    assert_eq!(status, 61);
    delay(12);
    // Test-only timer event parks the sole remaining task to exercise real idle.
    assert_eq!(syscall(CONTROL, [4, 0, 0]), 0);
    println!("USER wait all-waiting idle-resumed=ok");
    // A user fault must follow the same wake/reap path as an explicit exit.
    // More rounds than task slots also check that faulted children are reusable.
    for _ in 0..16 {
        let parent = getpid() as usize;
        let child = fork();
        assert!(child >= 0);
        if child == 0 {
            let mut waiting = false;
            for _ in 0..64 {
                let mut entries = [TaskInfo::default(); 8];
                let count = syscall(TASKINFO, [0, entries.as_mut_ptr() as usize, 8]);
                assert!(count > 0);
                if entries[..count as usize]
                    .iter()
                    .any(|entry| entry.pid == parent && entry.state == TASK_WAITING)
                {
                    waiting = true;
                    break;
                }
                yield_now();
            }
            assert!(waiting, "parent did not enter Waiting within 64 polls");
            unsafe {
                core::arch::asm!("unimp", options(noreturn));
            }
        }
        status = 123;
        assert_eq!(wait(child as usize, &mut status), child);
        assert_eq!(status, -11);
        assert_eq!(wait(child as usize, &mut status), ECHILD);
        let mut resources = MemoryInfo::default();
        assert_eq!(
            syscall(MEMINFO, [&mut resources as *mut _ as usize, 0, 0]),
            0
        );
        assert_eq!(resources.frames, baseline.frames);
        assert_eq!(resources.used, baseline.used);
        let mut entries = [TaskInfo::default(); 8];
        assert_eq!(syscall(TASKINFO, [0, entries.as_mut_ptr() as usize, 8]), 1);
    }
    println!("USER wait fault-exit rounds=16 status=-11 slots=reused resources=restored");
    let mut final_info = MemoryInfo::default();
    assert_eq!(
        syscall(MEMINFO, [&mut final_info as *mut _ as usize, 0, 0]),
        0
    );
    assert_eq!(final_info.frames, baseline.frames);
    assert_eq!(final_info.used, baseline.used);
    println!(
        "USER wait resources frames={} heap={} restored=ok",
        final_info.frames, final_info.used
    );
    println!("USER waitcheck complete");
    0
}
