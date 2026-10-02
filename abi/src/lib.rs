#![no_std]
pub const WRITE: usize = 64;
pub const READ: usize = 63;
pub const EXIT: usize = 93;
pub const YIELD: usize = 124;
pub const GETPID: usize = 172;
pub const FORK: usize = 220;
pub const EXEC: usize = 221;
pub const WAITPID: usize = 260;
pub const OPEN: usize = 56;
pub const CLOSE: usize = 57;
pub const SHUTDOWN: usize = 1000;
pub const ENOSYS: isize = -38;
pub const EFAULT: isize = -14;
pub const EINVAL: isize = -22;
pub const ENOENT: isize = -2;
pub const EBADF: isize = -9;
pub const EAGAIN: isize = -11;
