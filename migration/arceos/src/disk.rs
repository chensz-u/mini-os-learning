//! The ArceOS VirtIO transport for the existing 32 MiB MiniOS easy-fs format.
use crate::storage;
use axdriver::prelude::{AxBlockDevice, BlockDriverOps};
use easy_fs::{BLOCK_SZ, BlockDevice};
use kspin::SpinNoIrq;
use std::sync::Arc;

struct Device(SpinNoIrq<AxBlockDevice>);
static DEVICE: SpinNoIrq<Option<Arc<Device>>> = SpinNoIrq::new(None);

impl BlockDevice for Device {
    fn read_block(&self, sector: usize, bytes: &mut [u8]) {
        assert!(sector < storage::BLOCKS && bytes.len() == BLOCK_SZ);
        self.0
            .lock()
            .read_block(sector as u64, bytes)
            .expect("easy-fs sector read");
    }
    fn write_block(&self, sector: usize, bytes: &[u8]) {
        assert!(sector < storage::BLOCKS && bytes.len() == BLOCK_SZ);
        self.0
            .lock()
            .write_block(sector as u64, bytes)
            .expect("easy-fs sector write");
    }
}

pub fn mount() -> Result<(), isize> {
    let mut devices = axdriver::init_drivers().block;
    let block = devices.take_one().ok_or(mini_abi::ENOENT)?;
    if block.block_size() as usize != BLOCK_SZ || block.num_blocks() != storage::BLOCKS as u64 {
        return Err(mini_abi::EINVAL);
    }
    let device = Arc::try_new(Device(SpinNoIrq::new(block))).map_err(|_| mini_abi::ENOMEM)?;
    if !storage::mount(device.clone()) {
        return Err(mini_abi::EINVAL);
    }
    *DEVICE.lock() = Some(device);
    Ok(())
}

pub fn sync() -> Result<(), isize> {
    storage::sync();
    DEVICE
        .lock()
        .as_ref()
        .ok_or(mini_abi::ENOENT)?
        .0
        .lock()
        .flush()
        .map_err(|_| mini_abi::EIO)
}
