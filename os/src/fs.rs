//! Legacy boot and shutdown policy. File semantics live in mini-vfs.
use alloc::sync::Arc;
use easy_fs::BlockDevice;
pub use mini_vfs::*;

pub fn mount(disk: Arc<dyn BlockDevice>) -> bool {
    try_mount(disk).is_ok()
}

/// The original VirtIO driver uses writethrough and stops on a device error.
pub fn sync() {
    try_sync().expect("legacy filesystem sync")
}
