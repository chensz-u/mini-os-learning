//! The ArceOS VirtIO transport for the existing 32 MiB MiniOS easy-fs format.
use crate::storage;
use axdriver::prelude::{AxBlockDevice, BlockDriverOps};
use easy_fs::{BLOCK_SZ, BlockDevice, FsError};
use kspin::SpinNoIrq;
use std::{println, sync::Arc};

struct Device(SpinNoIrq<AxBlockDevice>);
static DEVICE: SpinNoIrq<Option<Arc<Device>>> = SpinNoIrq::new(None);

fn sector_error(op: &str, sector: usize) -> FsError {
    println!(
        "MINIOS ARCEOS disk error op={op} sector={sector} errno={}",
        mini_abi::EIO
    );
    FsError::Io
}

impl BlockDevice for Device {
    fn read_only(&self) -> bool {
        self.0.lock().read_only()
    }

    fn read_block(&self, sector: usize, bytes: &mut [u8]) {
        self.try_read_block(sector, bytes)
            .expect("easy-fs sector read");
    }
    fn try_read_block(&self, sector: usize, bytes: &mut [u8]) -> Result<(), FsError> {
        assert!(sector < storage::BLOCKS && bytes.len() == BLOCK_SZ);
        let result = self.0.lock().read_block(sector as u64, bytes);
        result.map_err(|_| sector_error("read", sector))
    }
    fn write_block(&self, sector: usize, bytes: &[u8]) {
        self.try_write_block(sector, bytes)
            .expect("easy-fs sector write");
    }
    fn try_write_block(&self, sector: usize, bytes: &[u8]) -> Result<(), FsError> {
        assert!(sector < storage::BLOCKS && bytes.len() == BLOCK_SZ);
        let result = self.0.lock().write_block(sector as u64, bytes);
        result.map_err(|_| sector_error("write", sector))
    }
}

pub fn mount() -> Result<(), isize> {
    let mut devices = axdriver::init_drivers().block;
    let block = devices.take_one().ok_or(mini_abi::ENOENT)?;
    if block.block_size() as usize != BLOCK_SZ || block.num_blocks() != storage::BLOCKS as u64 {
        return Err(mini_abi::EINVAL);
    }
    let device = Arc::try_new(Device(SpinNoIrq::new(block))).map_err(|_| mini_abi::ENOMEM)?;
    storage::try_mount(device.clone())?;
    *DEVICE.lock() = Some(device);
    Ok(())
}

pub fn sync() -> Result<(), isize> {
    storage::try_sync().inspect_err(|_| {
        if storage::mounted_root().is_some_and(|root| root.aborted()) {
            println!("MINIOS ARCEOS disk state=aborted");
        }
    })?;
    let device = DEVICE.lock().clone().ok_or(mini_abi::ENOENT)?;
    let result = device.0.lock().flush();
    result.map_err(|_| {
        println!("MINIOS ARCEOS disk error op=flush errno={}", mini_abi::EIO);
        mini_abi::EIO
    })
}
