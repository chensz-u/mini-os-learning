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
/// MiniOS descriptor-pair creation ABI: `usize[2]`, not POSIX `int[2]`.
pub const PIPE: usize = 1006;
/// Replace one task-local descriptor with a reference to another descriptor.
pub const DUP2: usize = 1007;
/// Exec with an argv vector while preserving each argument as a separate string.
pub const EXECV: usize = 1008;
pub const OPEN: usize = 56;
pub const CLOSE: usize = 57;
/// MiniOS FSTAT V1, regular files only. The descriptor is never advanced.
pub const FSTAT: usize = 80;
/// Sync shared pages of a regular file and wait for the volume barrier.
pub const FSYNC: usize = 82;
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FileStat {
    pub version: u64,
    pub inode: u64,
    pub size_bytes: u64,
    pub links: u64,
}

pub const OPEN_READ_ONLY: usize = 0;
pub const OPEN_WRITE_ONLY: usize = 1;
pub const OPEN_READ_WRITE: usize = 2;
pub const OPEN_CREATE: usize = 512;
pub const OPEN_TRUNCATE: usize = 1024;
pub const OPEN_APPEND: usize = 2048;
pub const SHUTDOWN: usize = 1000;
pub const ENOSYS: isize = -38;
pub const EACCES: isize = -13;
pub const EFAULT: isize = -14;
pub const EIO: isize = -5;
pub const EBUSY: isize = -16;
pub const EEXIST: isize = -17;
pub const ENOTDIR: isize = -20;
pub const EISDIR: isize = -21;
pub const ERANGE: isize = -34;
pub const ENAMETOOLONG: isize = -36;
pub const ENOTEMPTY: isize = -39;
pub const EINVAL: isize = -22;
pub const ENOENT: isize = -2;
pub const EBADF: isize = -9;
pub const EAGAIN: isize = -11;
pub const ENOSPC: isize = -28;
pub const EROFS: isize = -30;
pub const ENOMEM: isize = -12;
pub const EMFILE: isize = -24;
pub const ENFILE: isize = -23;
pub const EPIPE: isize = -32;
pub const ETIMEDOUT: isize = -110;
pub const ECHILD: isize = -10;
pub const READDIR: usize = 1001;
pub const TASKINFO: usize = 1002;
pub const MEMINFO: usize = 1003;
pub const BRK: usize = 214;
/// ArceOS port, data mappings. No fixed address or executable pages.
pub const MUNMAP: usize = 215;
pub const MMAP: usize = 222;
pub const MPROTECT: usize = 226;
pub const MINCORE: usize = 232;
pub const MADVISE: usize = 233;
pub const MADV_DONTNEED: usize = 4;
pub const PROT_READ: usize = 1;
pub const PROT_WRITE: usize = 2;
pub const MSYNC: usize = 227;
pub const MS_SYNC: usize = 4;
pub const MAP_SHARED: usize = 1;
pub const MAP_PRIVATE: usize = 2;
pub const MAP_ANONYMOUS: usize = 0x20;
pub const VMSTAT: usize = 1005;
/// V1 MiniOS-only VM statistics; MemoryInfo ABI remains unchanged.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct VmInfo {
    pub version: usize,
    pub global_frames: usize,
    pub global_data_frames: usize,
    pub global_table_frames: usize,
    pub resident_pages: usize,
    pub heap_base: usize,
    pub brk: usize,
    pub heap_limit: usize,
    pub heap_reserved_pages: usize,
    pub heap_resident_pages: usize,
    pub shared_pages: usize,
    pub cow_pages: usize,
    pub cow_copies: usize,
    pub cow_reuses: usize,
    pub lazy_allocations: usize,
    pub eager_bytes: usize,
    pub last_fork_data: usize,
    pub last_fork_tables: usize,
    pub last_fork_bytes: usize,
    pub peak_frames: usize,
    pub fork_mode: usize,
    pub process_cow_copies: usize,
    pub process_lazy: usize,
}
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
        EIO => "EIO",
        EBUSY => "EBUSY",
        EEXIST => "EEXIST",
        ENOTDIR => "ENOTDIR",
        EISDIR => "EISDIR",
        ERANGE => "ERANGE",
        ENAMETOOLONG => "ENAMETOOLONG",
        ENOTEMPTY => "ENOTEMPTY",
        EBADF => "EBADF",
        ECHILD => "ECHILD",
        EAGAIN => "EAGAIN",
        ENOMEM => "ENOMEM",
        EACCES => "EACCES",
        EFAULT => "EFAULT",
        EINVAL => "EINVAL",
        EMFILE => "EMFILE",
        ENFILE => "ENFILE",
        EPIPE => "EPIPE",
        ETIMEDOUT => "ETIMEDOUT",
        ENOSPC => "ENOSPC",
        EROFS => "EROFS",
        ENOSYS => "ENOSYS",
        _ => "UNKNOWN",
    }
}

/// MiniOS fixed-layout filesystem snapshot, version 1 (112 bytes).
pub const STATFS: usize = 1009;
/// Remove a regular-file path; live handles retain the inode.
pub const UNLINK: usize = 1010;
pub const MKDIR: usize = 1011;
pub const RMDIR: usize = 1012;
pub const CHDIR: usize = 1013;
pub const GETCWD: usize = 1014;
pub const READDIRAT: usize = 1015;
/// Like READ, but a nonempty request on a console input waits for a byte.
pub const READ_WAIT: usize = 1016;
/// ArceOS shared anonymous mappings. Compare and sleep, or wake up to a limit.
pub const WAIT_WORD: usize = 1017;
pub const WAKE_WORD: usize = 1018;
/// Same word comparison as WAIT_WORD, with an absolute monotonic deadline in a2.
pub const WAIT_WORD_UNTIL: usize = 1019;
/// Nanoseconds on this boot's monotonic clock. All arguments reserved (zero).
pub const MONOTONIC_NS: usize = 1020;
/// Wait for a child with a monotonic deadline in nanoseconds.
pub const WAITPID_UNTIL: usize = 1021;
pub const DIRECTORY_ABI_VERSION: usize = 1;
pub const PATH_MAX: usize = 255;
pub const NAME_MAX: usize = 27;
pub const DIRECTORY_DEPTH_MAX: usize = 8;
pub const DIRENT_FILE: u64 = 1;
pub const DIRENT_DIRECTORY: u64 = 2;
/// READDIRAT V1: six little-endian u64 fields, 48 bytes, 8-byte alignment.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct ReadDirRequest {
    pub path_ptr: u64,
    pub path_len: u64,
    pub start: u64,
    pub out_ptr: u64,
    pub capacity: u64,
    pub reserved: u64,
}
/// Visible directory entry; internal parent records are never returned.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct DirEntryInfo {
    pub name: [u8; 32],
    pub kind: u64,
    pub size: u64,
}
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct FsInfo {
    pub version: u64,
    pub struct_size: u64,
    pub block_size: u64,
    pub data_blocks: u64,
    pub free_data_blocks: u64,
    pub inodes: u64,
    pub free_inodes: u64,
    pub visible_files: u64,
    pub logical_bytes: u64,
    pub quota_bytes: u64,
    pub file_limit_bytes: u64,
    pub unlinked_files: u64,
    pub open_descriptions: u64,
    pub open_file_fds: u64,
}

#[cfg(test)]
mod directory_tests {
    #[test]
    fn directory_layout_keeps_fixed_u64_wire_fields_and_old_abis() {
        use core::mem::{align_of, offset_of, size_of};
        assert_eq!(size_of::<super::ReadDirRequest>(), 48);
        assert_eq!(align_of::<super::ReadDirRequest>(), 8);
        assert_eq!(offset_of!(super::ReadDirRequest, reserved), 40);
        assert_eq!(size_of::<super::DirEntryInfo>(), 48);
        assert_eq!(align_of::<super::DirEntryInfo>(), 8);
        assert_eq!(offset_of!(super::DirEntryInfo, kind), 32);
        assert_eq!(offset_of!(super::DirEntryInfo, size), 40);
        assert_eq!(size_of::<super::FsInfo>(), 112);
        assert_eq!(size_of::<super::FileInfo>(), 40);
        assert_eq!(super::UNLINK, 1010);
        assert_eq!(
            [
                super::MKDIR,
                super::RMDIR,
                super::CHDIR,
                super::GETCWD,
                super::READDIRAT
            ],
            [1011, 1012, 1013, 1014, 1015]
        );
    }

    #[test]
    fn directory_errors_have_stable_names() {
        for (error, name) in [
            (-5, "EIO"),
            (-16, "EBUSY"),
            (-17, "EEXIST"),
            (-20, "ENOTDIR"),
            (-21, "EISDIR"),
            (-30, "EROFS"),
            (-34, "ERANGE"),
            (-36, "ENAMETOOLONG"),
            (-39, "ENOTEMPTY"),
        ] {
            assert_eq!(super::errno_name(error), name);
        }
    }
}
