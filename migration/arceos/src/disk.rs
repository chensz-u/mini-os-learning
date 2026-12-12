//! VirtIO transport for plain and journaled MiniOS volumes.
use crate::storage;
use axdriver::prelude::{AxBlockDevice, BlockDriverOps};
use easy_fs::{
    BLOCK_SZ, BlockDevice, FsError,
    journal::{Journal, VOLUME_BLOCKS},
};
use kspin::SpinNoIrq;
use std::{println, sync::Arc};

struct Device {
    block: SpinNoIrq<AxBlockDevice>,
    sectors: usize,
}
static DEVICE: SpinNoIrq<Option<Arc<Device>>> = SpinNoIrq::new(None);

fn sector_error(op: &str, sector: usize) -> FsError {
    println!(
        "MINIOS ARCEOS disk error op={op} sector={sector} errno={}",
        mini_abi::EIO
    );
    FsError::Io
}

impl BlockDevice for Device {
    fn barrier(&self) -> Result<(), FsError> {
        let result = self.block.lock().flush();
        result.map_err(|_| {
            println!("MINIOS ARCEOS disk error op=flush errno={}", mini_abi::EIO);
            FsError::Io
        })
    }

    fn read_only(&self) -> bool {
        self.block.lock().read_only()
    }

    fn read_block(&self, sector: usize, bytes: &mut [u8]) {
        self.try_read_block(sector, bytes)
            .expect("easy-fs sector read");
    }
    fn try_read_block(&self, sector: usize, bytes: &mut [u8]) -> Result<(), FsError> {
        assert!(sector < self.sectors && bytes.len() == BLOCK_SZ);
        let result = self.block.lock().read_block(sector as u64, bytes);
        result.map_err(|_| sector_error("read", sector))
    }
    fn write_block(&self, sector: usize, bytes: &[u8]) {
        self.try_write_block(sector, bytes)
            .expect("easy-fs sector write");
    }
    fn try_write_block(&self, sector: usize, bytes: &[u8]) -> Result<(), FsError> {
        assert!(sector < self.sectors && bytes.len() == BLOCK_SZ);
        let result = self.block.lock().write_block(sector as u64, bytes);
        result.map_err(|_| sector_error("write", sector))
    }
}

pub fn mount() -> Result<(), isize> {
    let mut devices = axdriver::init_drivers().block;
    let block = devices.take_one().ok_or(mini_abi::ENOENT)?;
    let sectors = block.num_blocks() as usize;
    if block.block_size() as usize != BLOCK_SZ
        || !matches!(sectors, storage::BLOCKS | VOLUME_BLOCKS)
    {
        return Err(mini_abi::EINVAL);
    }
    let device = Arc::try_new(Device {
        block: SpinNoIrq::new(block),
        sectors,
    })
    .map_err(|_| mini_abi::ENOMEM)?;
    if sectors == VOLUME_BLOCKS {
        let journal = Journal::open(device.clone()).map_err(storage::errno)?;
        let replayed = journal.replayed();
        storage::try_mount(Arc::try_new(journal).map_err(|_| mini_abi::ENOMEM)?)?;
        println!("MINIOS ARCEOS journal v=1 replayed={replayed}");
    } else {
        storage::try_mount(device.clone())?;
    }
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
    device.barrier().map_err(storage::errno)
}
