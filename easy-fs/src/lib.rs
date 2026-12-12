//!An easy file system isolated from the kernel
#![no_std]
#![deny(missing_docs)]
extern crate alloc;
mod bitmap;
mod block_cache;
mod block_dev;
mod efs;
pub mod journal;
mod layout;
mod vfs;
/// Scoped single-shot allocation failure control, absent from normal builds.
#[cfg(feature = "directory-test")]
pub mod allocation_failure {
    use spin::Mutex;
    static STATE: Mutex<(Option<usize>, usize, bool)> = Mutex::new((None, 0, false));
    /// Fail the zero-based allocation attempt `after`, then permit later attempts.
    pub fn arm(after: usize) {
        *STATE.lock() = (Some(after), 0, false);
    }
    /// Disarm and report actual allocation attempts and whether failure fired.
    pub fn finish() -> (usize, bool) {
        let mut state = STATE.lock();
        let result = (state.1, state.2);
        *state = (None, 0, false);
        result
    }
    pub(crate) fn fail() -> bool {
        let mut state = STATE.lock();
        if let Some(after) = state.0 {
            let attempt = state.1;
            state.1 += 1;
            if attempt == after && !state.2 {
                state.2 = true;
                return true;
            }
        }
        false
    }
}
/// Use a block size of 512 bytes
pub const BLOCK_SZ: usize = 512;
use bitmap::Bitmap;
pub use block_cache::{block_cache_sync_all, try_block_cache_sync_all};
use block_cache::{get_block_cache, try_get_block_cache};
pub use block_dev::BlockDevice;
pub use efs::EasyFileSystem;
use layout::*;
pub use vfs::Inode;
/// Recoverable filesystem operation failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FsError {
    /// The storage device could not complete a block request.
    Io,
    /// The backing device does not allow mutations.
    ReadOnly,
    /// The valid disk allocation range is exhausted.
    NoSpace,
    /// Preparation storage could not be reserved.
    NoMemory,
    /// Invalid name, size or inode operation.
    Invalid,
    /// The directory name does not exist.
    NotFound,
    /// The directory name already exists.
    Exists,
    /// The operation requires a directory.
    NotDir,
    /// A directory cannot be accessed as an ordinary file.
    IsDir,
    /// A directory still contains visible children.
    NotEmpty,
    /// An inode identity or persisted parent relationship is invalid.
    Corrupt,
}
/// Physical allocation snapshot, including directory and index blocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpaceInfo {
    /// Number of valid allocatable data area blocks.
    pub data_blocks: usize,
    /// Number of free valid data area blocks.
    pub free_data_blocks: usize,
    /// Number of inode slots, including root.
    pub inodes: usize,
    /// Number of free inode slots.
    pub free_inodes: usize,
}
