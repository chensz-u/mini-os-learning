#![allow(dead_code, unused_imports)]
use mini_user::*;
#[path = "unlink_test_support.rs"]
mod old;
pub use old::{
    byte, create, line, memory, opened, reap, restored, same_disk, stats, tasks, waiting,
};
pub fn pathcall(n: usize, p: &str) -> isize {
    syscall(n, [p.as_ptr() as usize, p.len(), 0])
}
pub fn dm(p: &str) -> isize {
    pathcall(1011, p)
}
pub fn dr(p: &str) -> isize {
    pathcall(1012, p)
}
pub fn dc(p: &str) -> isize {
    pathcall(1013, p)
}
pub fn cwd(expected: &str) {
    let mut b = [0xa5; 256];
    let n = syscall(1014, [b.as_mut_ptr() as usize, b.len(), 0]);
    assert_eq!(n, expected.len() as isize);
    assert_eq!(&b[..n as usize], expected.as_bytes());
    assert_eq!(b[n as usize], 0xa5);
}
pub fn dp(op: usize, a: usize, b: usize) -> u64 {
    let r = syscall(1103, [op, a, b]);
    assert!(r >= 0, "directory probe {}: {}", op, r);
    r as u64
}
pub fn identity(p: &str) -> u64 {
    dp(1, p.as_ptr() as usize, p.len())
}
pub fn current() -> u64 {
    dp(0, 0, 0)
}
pub fn users(id: u64) -> u64 {
    dp(2, id as usize, 0)
}
pub fn content(p: &str, expected: &[u8]) {
    let f = opened(p, 0);
    let mut b = [0; 64];
    assert_eq!(read(f, &mut b), expected.len() as isize);
    assert_eq!(&b[..expected.len()], expected);
    assert_eq!(read(f, &mut b), 0);
    assert_eq!(close(f), 0);
}
pub fn event(stage: &str, id: u64, result: isize) {
    line(format_args!(
        "USER directory event stage={} pid={} inode={} cwd={} users={} result={}\n",
        stage,
        getpid(),
        id,
        current(),
        users(id),
        result
    ));
}
pub fn snapshot(prefix: &str, round: usize) {
    let s = stats();
    let m = memory();
    let (_, n) = tasks();
    line(format_args!("USER directoryspace {} round={} free_blocks={} free_inodes={} visible={} logical={} unlinked={} opens={} fds={} frames={} heap={} tasks={} cwd={}\n",prefix,round,s.free_data_blocks,s.free_inodes,s.visible_files,s.logical_bytes,s.unlinked_files,s.open_descriptions,s.open_file_fds,m.frames,m.used,n,current()));
}
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: [u8; 32],
    pub kind: u64,
    pub size: u64,
}
impl Entry {
    pub const fn empty() -> Self {
        Self {
            name: [0; 32],
            kind: 0,
            size: 0,
        }
    }
}
pub fn entries(p: &str, start: usize, out: &mut [Entry]) -> isize {
    let req = [
        p.as_ptr() as u64,
        p.len() as u64,
        start as u64,
        out.as_mut_ptr() as u64,
        out.len() as u64,
        0,
    ];
    syscall(1015, [req.as_ptr() as usize, 48, 1])
}
