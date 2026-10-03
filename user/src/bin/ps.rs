#![no_std]
#![no_main]
use mini_user::*;
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let mut entries = [TaskInfo::default(); 8];
    let count = syscall(TASKINFO, [0, entries.as_mut_ptr() as usize, entries.len()]);
    if count < 0 {
        println!("ps: {} ({})", count, errno_name(count));
        return 1;
    }
    println!("PID PPID STATE NAME");
    for entry in &entries[..count as usize] {
        let len = entry.name.iter().position(|&b| b == 0).unwrap_or(32);
        let state = match entry.state {
            TASK_READY => "ready",
            TASK_RUNNING => "running",
            TASK_ZOMBIE => "zombie",
            TASK_WAITING => "waiting",
            _ => "?",
        };
        println!(
            "{} {} {} {}",
            entry.pid,
            entry.parent,
            state,
            core::str::from_utf8(&entry.name[..len]).unwrap_or("?")
        );
    }
    0
}
