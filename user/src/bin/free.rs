#![no_std]
#![no_main]
use mini_user::*;
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let mut info = MemoryInfo::default();
    let result = syscall(MEMINFO, [&mut info as *mut MemoryInfo as usize, 0, 0]);
    if result < 0 {
        println!("free: {} ({})", result, errno_name(result));
        return 1;
    }
    println!(
        "heap total={} used={} free={} frames={} max_tasks={}",
        info.total,
        info.used,
        info.total - info.used,
        info.frames,
        info.max_tasks
    );
    0
}
