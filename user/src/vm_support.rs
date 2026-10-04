//! Bounded coordination for the memory demonstrations and target tests.
use crate::*;
pub const PAGE: usize = 4096;
pub fn waiting(pid: usize) {
    for _ in 0..64 {
        let mut entries = [TaskInfo::default(); 8];
        let n = syscall(TASKINFO, [0, entries.as_mut_ptr() as usize, 8]);
        assert!(n > 0 && n <= 8);
        if entries[..n as usize]
            .iter()
            .any(|e| e.pid == pid && e.state == TASK_WAITING)
        {
            return;
        }
        yield_now();
    }
    panic!("VM coordination: pid={} not Waiting after 64 polls", pid);
}
pub fn reap(pid: isize, expected: i32) {
    let mut status = 999;
    assert_eq!(waitpid(pid as usize, &mut status), pid);
    assert_eq!(status, expected);
}
pub fn memory() -> MemoryInfo {
    let mut m = MemoryInfo::default();
    assert_eq!(syscall(MEMINFO, [&mut m as *mut _ as usize, 0, 0]), 0);
    m
}
pub unsafe fn byte(address: usize) -> u8 {
    (address as *const u8).read_volatile()
}
pub unsafe fn put(address: usize, value: u8) {
    (address as *mut u8).write_volatile(value);
}
