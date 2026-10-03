#![no_std]
pub const WRITE: usize = 64;
pub const READ: usize = 63;
pub const EXIT: usize = 93;
pub const YIELD: usize = 124;
pub const GETPID: usize = 172;
pub const FORK: usize = 220;
pub const EXEC: usize = 221;
pub const WAITPID: usize = 260;
/// New blocking wait. 260 retains its v0.3/v0.4 nonblocking ABI.
pub const WAITPID_BLOCK: usize = 1004;
pub const OPEN: usize = 56;
pub const CLOSE: usize = 57;
pub const SHUTDOWN: usize = 1000;
pub const ENOSYS: isize = -38;
pub const EFAULT: isize = -14;
pub const EINVAL: isize = -22;
pub const ENOENT: isize = -2;
pub const EBADF: isize = -9;
pub const EAGAIN: isize = -11;
pub const ENOSPC: isize = -28;
pub const ENOMEM: isize = -12;
pub const EMFILE: isize = -24;
pub const ECHILD: isize = -10;
pub const READDIR: usize = 1001;
pub const TASKINFO: usize = 1002;
pub const MEMINFO: usize = 1003;
pub const TASK_READY: usize = 1;
pub const TASK_RUNNING: usize = 2;
pub const TASK_ZOMBIE: usize = 3;
pub const TASK_WAITING: usize = 4;
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FileInfo {
    pub name: [u8; 32],
    pub size: usize,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct TaskInfo {
    pub pid: usize,
    pub parent: usize,
    pub state: usize,
    pub name: [u8; 32],
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct MemoryInfo {
    pub total: usize,
    pub used: usize,
    pub frames: usize,
    pub max_tasks: usize,
}
pub fn errno_name(error: isize) -> &'static str {
    match error {
        -1 => "EPERM",
        ENOENT => "ENOENT",
        EBADF => "EBADF",
        ECHILD => "ECHILD",
        EAGAIN => "EAGAIN",
        ENOMEM => "ENOMEM",
        EFAULT => "EFAULT",
        EINVAL => "EINVAL",
        EMFILE => "EMFILE",
        ENOSPC => "ENOSPC",
        ENOSYS => "ENOSYS",
        _ => "UNKNOWN",
    }
}
