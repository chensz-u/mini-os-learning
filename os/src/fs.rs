//! A mounted easy-fs image; image creation belongs to the host packer.
extern crate alloc;
use alloc::alloc::{alloc_zeroed, dealloc};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::alloc::Layout;
use core::ptr::NonNull;
use easy_fs::{block_cache_sync_all, BlockDevice, EasyFileSystem, Inode, BLOCK_SZ};
use spin::Mutex;
use virtio_drivers::{Hal, MmioTransport, PhysAddr, VirtAddr, VirtIOBlk, VirtIOHeader};

const BLOCKS: usize = 65536;
const FILE_LIMIT: usize = 1024 * 1024;
const TOTAL_LIMIT: usize = 24 * FILE_LIMIT;
const ENTRY_LIMIT: usize = 64;
const CREATE: usize = mini_abi::OPEN_CREATE;
const TRUNCATE: usize = mini_abi::OPEN_TRUNCATE;
const APPEND: usize = mini_abi::OPEN_APPEND;

static ROOT: Mutex<Option<Arc<Inode>>> = Mutex::new(None);

struct IdentityHal;
impl Hal for IdentityHal {
    fn dma_alloc(pages: usize) -> PhysAddr {
        let Some(size) = pages.checked_mul(4096) else {
            return 0;
        };
        let Ok(layout) = Layout::from_size_align(size, 4096) else {
            return 0;
        };
        if size == 0 {
            return 0;
        }
        // The supervisor heap is physically contiguous and identity mapped. The
        // driver's DMA guard owns the pages until its matching deallocation.
        unsafe { alloc_zeroed(layout) as usize }
    }
    fn dma_dealloc(address: PhysAddr, pages: usize) -> i32 {
        let Some(size) = pages.checked_mul(4096) else {
            return -1;
        };
        let Ok(layout) = Layout::from_size_align(size, 4096) else {
            return -1;
        };
        if address == 0 || size == 0 {
            return -1;
        }
        unsafe {
            dealloc(address as *mut u8, layout);
        }
        0
    }
    fn phys_to_virt(address: PhysAddr) -> VirtAddr {
        address
    }
    fn virt_to_phys(address: VirtAddr) -> PhysAddr {
        address
    }
}

struct DeviceBlock(Mutex<VirtIOBlk<IdentityHal, MmioTransport>>);
// The MMIO and queue pointers remain valid for this device's lifetime. All
// accesses are serialized by the mutex, on one hart with SIE off in the kernel.
unsafe impl Send for DeviceBlock {}
unsafe impl Sync for DeviceBlock {}

impl BlockDevice for DeviceBlock {
    fn read_block(&self, block: usize, bytes: &mut [u8]) {
        assert!(block < BLOCKS && bytes.len() == BLOCK_SZ);
        let mut driver = self.0.lock();
        driver.read_block(block, bytes).expect("VirtIO block read");
        driver.ack_interrupt();
    }
    fn write_block(&self, block: usize, bytes: &[u8]) {
        assert!(block < BLOCKS && bytes.len() == BLOCK_SZ);
        let mut driver = self.0.lock();
        driver
            .write_block(block, bytes)
            .expect("VirtIO block write");
        driver.ack_interrupt();
    }
}

/// Mount the existing fixed-size image. Missing devices/images keep M1 usable.
pub fn init() -> bool {
    if ROOT.lock().is_some() {
        return true;
    }
    for address in (0x1000_1000usize..=0x1000_8000).step_by(4096) {
        // QEMU may place its first attached disk at the last virtio-mmio slot.
        let magic = unsafe { (address as *const u32).read_volatile() };
        let device = unsafe { ((address + 8) as *const u32).read_volatile() };
        if magic != 0x7472_6976 || device != 2 {
            continue;
        }
        let capacity = unsafe {
            ((address + 0x100) as *const u32).read_volatile() as u64
                | (((address + 0x104) as *const u32).read_volatile() as u64) << 32
        };
        if capacity < BLOCKS as u64 {
            return false;
        }
        let header = NonNull::new(address as *mut VirtIOHeader).unwrap();
        let Ok(transport) = (unsafe { MmioTransport::new(header) }) else {
            return false;
        };
        let Ok(driver) = VirtIOBlk::<IdentityHal, _>::new(transport) else {
            return false;
        };
        let disk: Arc<dyn BlockDevice> = Arc::new(DeviceBlock(Mutex::new(driver)));
        let mut superblock = [0u8; BLOCK_SZ];
        disk.read_block(0, &mut superblock);
        if !valid_superblock(&superblock) {
            return false;
        }
        let filesystem = EasyFileSystem::open(disk);
        let root = Arc::new(EasyFileSystem::root_inode(&filesystem));
        let names = root.ls();
        if names.len() > ENTRY_LIMIT {
            return false;
        }
        let mut total = 0;
        for name in &names {
            if !valid_name(name) {
                return false;
            }
            let size = root.find(name).unwrap().size();
            if size > FILE_LIMIT {
                return false;
            }
            total += size;
        }
        if total > TOTAL_LIMIT {
            return false;
        }
        *ROOT.lock() = Some(root);
        return true;
    }
    false
}

fn valid_superblock(bytes: &[u8; BLOCK_SZ]) -> bool {
    // Exact layout produced by the host packer: 4096 inodes, 32 MiB image.
    let expected = [0x3b80_0001u32, BLOCKS as u32, 1, 1024, 16, 64494];
    expected.iter().enumerate().all(|(i, expected)| {
        u32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap()) == *expected
    })
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 27
        && name != "."
        && name != ".."
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

pub fn root() -> Arc<Inode> {
    ROOT.lock()
        .as_ref()
        .expect("filesystem is not mounted")
        .clone()
}

/// Read bounded ELF bytes; the loader validates the complete ELF structure.
pub fn read_program(name: &str) -> Result<Vec<u8>, isize> {
    if !valid_name(name) {
        return Err(mini_abi::EINVAL);
    }
    let root = ROOT.lock().as_ref().ok_or(mini_abi::ENOENT)?.clone();
    let inode = root.find(name).ok_or(mini_abi::ENOENT)?;
    let size = inode.size();
    if size > FILE_LIMIT {
        return Err(mini_abi::EINVAL);
    }
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(size)
        .map_err(|_| mini_abi::ENOMEM)?;
    bytes.resize(size, 0);
    if inode.read_at(0, &mut bytes) != size {
        return Err(mini_abi::EINVAL);
    }
    Ok(bytes)
}

pub fn directory(start: usize, entries: &mut [mini_abi::FileInfo]) -> Result<usize, isize> {
    let root = ROOT.lock().as_ref().ok_or(mini_abi::ENOENT)?.clone();
    let names = root.ls();
    let mut count = 0;
    for name in names.iter().skip(start).take(entries.len()) {
        let entry = &mut entries[count];
        entry.name = [0; 32];
        entry.name[..name.len()].copy_from_slice(name.as_bytes());
        entry.size = root.find(name).ok_or(mini_abi::ENOENT)?.size();
        count += 1;
    }
    Ok(count)
}

/// Flush easy-fs caches to the polling block driver. Use QEMU cache=writethrough;
/// virtio-drivers 0.1.0 has no block flush API. This is normal-close durability,
/// without journaling or power-loss/crash recovery guarantees.
pub fn sync() {
    block_cache_sync_all();
}

#[derive(Clone)]
pub struct OpenFile {
    pub inode: Arc<Inode>,
    pub offset: usize,
    pub readable: bool,
    pub writable: bool,
    append: bool,
}

pub fn open(name: &str, flags: usize) -> Result<OpenFile, isize> {
    let mode = flags & 3;
    let readable = mode == 0 || mode == 2;
    let writable = mode == 1 || mode == 2;
    if !valid_name(name)
        || mode == 3
        || flags & !(3 | CREATE | TRUNCATE | APPEND) != 0
        || flags & (TRUNCATE | APPEND) != 0 && !writable
    {
        return Err(mini_abi::EINVAL);
    }
    let root = ROOT.lock().as_ref().ok_or(mini_abi::ENOENT)?.clone();
    let inode = match root.find(name) {
        Some(inode) => inode,
        None if flags & CREATE != 0 => {
            if root.ls().len() >= ENTRY_LIMIT {
                return Err(mini_abi::ENOSPC);
            }
            root.create(name).ok_or(mini_abi::ENOSPC)?
        }
        None => return Err(mini_abi::ENOENT),
    };
    if flags & TRUNCATE != 0 {
        inode.clear();
    }
    Ok(OpenFile {
        inode,
        offset: 0,
        readable,
        writable,
        append: flags & APPEND != 0,
    })
}

impl OpenFile {
    pub fn readable(&self) -> bool {
        self.readable
    }
    pub fn writable(&self) -> bool {
        self.writable
    }
    pub fn read(&mut self, bytes: &mut [u8]) -> Result<usize, isize> {
        if !self.readable {
            return Err(mini_abi::EBADF);
        }
        self.offset
            .checked_add(bytes.len())
            .ok_or(mini_abi::EINVAL)?;
        let size = self.inode.read_at(self.offset, bytes);
        self.offset += size;
        Ok(size)
    }
    pub fn write(&mut self, bytes: &[u8]) -> Result<usize, isize> {
        if !self.writable {
            return Err(mini_abi::EBADF);
        }
        if self.append {
            self.offset = self.inode.size();
        }
        let end = self
            .offset
            .checked_add(bytes.len())
            .ok_or(mini_abi::EINVAL)?;
        if end > FILE_LIMIT {
            return Err(mini_abi::ENOSPC);
        }
        if bytes.is_empty() {
            return Ok(0);
        }
        let old_size = self.inode.size();
        if end > old_size {
            let root = ROOT.lock().as_ref().ok_or(mini_abi::ENOENT)?.clone();
            let used: usize = root
                .ls()
                .iter()
                .map(|name| root.find(name).unwrap().size())
                .sum();
            if used + end - old_size > TOTAL_LIMIT {
                return Err(mini_abi::ENOSPC);
            }
        }
        let size = self.inode.write_at(self.offset, bytes);
        self.offset += size;
        Ok(size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use easy_fs::{BlockDevice, EasyFileSystem, BLOCK_SZ};
    use std::vec;

    struct MemoryDisk(Mutex<alloc::vec::Vec<u8>>);
    impl BlockDevice for MemoryDisk {
        fn read_block(&self, id: usize, bytes: &mut [u8]) {
            bytes.copy_from_slice(&self.0.lock()[id * BLOCK_SZ..(id + 1) * BLOCK_SZ]);
        }
        fn write_block(&self, id: usize, bytes: &[u8]) {
            self.0.lock()[id * BLOCK_SZ..(id + 1) * BLOCK_SZ].copy_from_slice(bytes);
        }
    }

    #[test]
    fn file_access_modes_validation_eof_and_growth_limits() {
        let disk: Arc<dyn BlockDevice> =
            Arc::new(MemoryDisk(Mutex::new(vec![0; 32 * 1024 * 1024])));
        let filesystem = EasyFileSystem::create(disk, 65536, 1);
        *ROOT.lock() = Some(Arc::new(EasyFileSystem::root_inode(&filesystem)));
        assert!(matches!(open("note.txt", 0), Err(mini_abi::ENOENT)));
        assert!(matches!(open("../bad", 512), Err(mini_abi::EINVAL)));
        assert!(matches!(open("bad", 3), Err(mini_abi::EINVAL)));
        assert!(matches!(open("bad", 4096), Err(mini_abi::EINVAL)));
        assert!(matches!(open("bad", 1024), Err(mini_abi::EINVAL)));
        let mut file = open("note.txt", 512 | 2).expect("create read/write file");
        assert_eq!(file.write(b"persistent note"), Ok(15));
        let mut read_only = open("note.txt", 0).unwrap();
        assert_eq!(read_only.write(b"bad"), Err(mini_abi::EBADF));
        let mut bytes = [0; 32];
        assert_eq!(read_only.read(&mut bytes), Ok(15));
        assert_eq!(&bytes[..15], b"persistent note");
        assert_eq!(read_only.read(&mut bytes), Ok(0));
        let mut write_only = open("note.txt", 1).unwrap();
        assert_eq!(write_only.read(&mut bytes), Err(mini_abi::EBADF));
        file.offset = 1024 * 1024;
        assert_eq!(file.write(b"x"), Err(-28));
        file.offset = usize::MAX;
        assert_eq!(file.write(b"x"), Err(mini_abi::EINVAL));
        let _truncated = open("note.txt", 1 | 1024).unwrap();
        let mut empty = open("note.txt", 0).unwrap();
        assert_eq!(empty.read(&mut bytes), Ok(0));
    }
}
