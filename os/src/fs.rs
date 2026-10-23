//! A mounted easy-fs image; image creation belongs to the host packer.
extern crate alloc;
use alloc::alloc::{alloc_zeroed, dealloc};
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;
use core::alloc::Layout;
use core::ptr::NonNull;
#[cfg(file_probe)]
use core::sync::atomic::AtomicUsize;
use core::sync::atomic::{AtomicBool, Ordering};
use easy_fs::{block_cache_sync_all, BlockDevice, EasyFileSystem, FsError, Inode, BLOCK_SZ};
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
        if tree_usage(&root).is_err() {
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

pub fn mounted_root() -> Option<Arc<Inode>> {
    ROOT.lock().clone()
}

pub fn validate_path(path: &str) -> Result<(), isize> {
    if path.is_empty() {
        return Err(mini_abi::EINVAL);
    }
    if path.len() > 255 {
        return Err(mini_abi::ENAMETOOLONG);
    }
    for part in path.split('/').filter(|part| !part.is_empty()) {
        if part.len() > 27 {
            return Err(mini_abi::ENAMETOOLONG);
        }
        if !part
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        {
            return Err(mini_abi::EINVAL);
        }
    }
    Ok(())
}

fn depth(inode: &Arc<Inode>) -> Result<usize, isize> {
    let mut node = inode.clone();
    let mut seen = [u32::MAX; 9];
    for level in 0..=8 {
        let id = node.inode_id();
        if id == 0 {
            return Ok(level);
        }
        if seen[..level].contains(&id) {
            return Err(mini_abi::EIO);
        }
        seen[level] = id;
        let parent = node.parent_id().map_err(errno)?;
        node = node.inode_by_id(parent).map_err(errno)?;
        if !node.is_dir() {
            return Err(mini_abi::EIO);
        }
    }
    Err(mini_abi::ENAMETOOLONG)
}

fn step(current: &Arc<Inode>, part: &str) -> Result<Arc<Inode>, isize> {
    if !current.is_dir() {
        return Err(mini_abi::ENOTDIR);
    }
    match part {
        "." => Ok(current.clone()),
        ".." => current
            .inode_by_id(current.parent_id().map_err(errno)?)
            .map_err(errno),
        _ => current.find(part).ok_or(mini_abi::ENOENT),
    }
}

pub fn resolve(cwd: &Arc<Inode>, path: &str) -> Result<Arc<Inode>, isize> {
    validate_path(path)?;
    let mut current = if path.starts_with('/') {
        root()
    } else {
        cwd.clone()
    };
    for part in path.split('/').filter(|part| !part.is_empty()) {
        current = step(&current, part)?;
        if current.is_dir() {
            depth(&current)?;
        }
    }
    if path.ends_with('/') && !current.is_dir() {
        return Err(mini_abi::ENOTDIR);
    }
    Ok(current)
}

fn parent<'a>(cwd: &Arc<Inode>, path: &'a str) -> Result<(Arc<Inode>, &'a str), isize> {
    validate_path(path)?;
    let mut parts = path.split('/').filter(|part| !part.is_empty()).peekable();
    let mut current = if path.starts_with('/') {
        root()
    } else {
        cwd.clone()
    };
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            if !current.is_dir() {
                return Err(mini_abi::ENOTDIR);
            }
            return Ok((current, part));
        }
        current = step(&current, part)?;
        if current.is_dir() {
            depth(&current)?;
        }
    }
    Err(mini_abi::EBUSY)
}

/// Bounded tree walk, with real parent checks. Directories do not use logical quota.
fn tree_usage(root: &Arc<Inode>) -> Result<(usize, usize), isize> {
    let mut pending = Vec::new();
    pending
        .try_reserve_exact(65)
        .map_err(|_| mini_abi::ENOMEM)?;
    pending.push((root.clone(), 0usize));
    let mut seen = [u32::MAX; 65];
    let mut visited = 0;
    let mut count = 0;
    let mut bytes = 0usize;
    while let Some((dir, level)) = pending.pop() {
        if !dir.is_dir() || level > 8 || visited == seen.len() {
            return Err(mini_abi::EIO);
        }
        let id = dir.inode_id();
        if seen[..visited].contains(&id) {
            return Err(mini_abi::EIO);
        }
        seen[visited] = id;
        visited += 1;
        for name in dir.ls() {
            if !valid_name(&name) {
                return Err(mini_abi::EIO);
            }
            count += 1;
            if count > ENTRY_LIMIT {
                return Err(mini_abi::ENOSPC);
            }
            let child = dir.find(&name).ok_or(mini_abi::EIO)?;
            if child.is_dir() {
                if child.parent_id().map_err(errno)? != id {
                    return Err(mini_abi::EIO);
                }
                pending.push((child, level + 1));
            } else {
                if child.size() > FILE_LIMIT {
                    return Err(mini_abi::ENOSPC);
                }
                bytes = bytes.checked_add(child.size()).ok_or(mini_abi::EIO)?;
            }
        }
    }
    if bytes > TOTAL_LIMIT {
        return Err(mini_abi::ENOSPC);
    }
    Ok((count, bytes))
}

pub fn mkdir_at(cwd: &Arc<Inode>, path: &str) -> Result<(), isize> {
    let (dir, name) = parent(cwd, path)?;
    if !valid_name(name) {
        return Err(mini_abi::EINVAL);
    }
    if let Some(inode) = dir.find(name) {
        if path.ends_with('/') && !inode.is_dir() {
            return Err(mini_abi::ENOTDIR);
        }
        return Err(mini_abi::EEXIST);
    }
    if depth(&dir)? >= 8 {
        return Err(mini_abi::ENAMETOOLONG);
    }
    if tree_usage(&root())?.0 >= ENTRY_LIMIT {
        return Err(mini_abi::ENOSPC);
    }
    dir.mkdir_checked(name).map_err(errno)?;
    Ok(())
}

pub fn rmdir_at(cwd: &Arc<Inode>, path: &str, busy: impl FnOnce(u32) -> bool) -> Result<(), isize> {
    let (dir, name) = parent(cwd, path)?;
    if name == "." || name == ".." {
        return Err(mini_abi::EINVAL);
    }
    let inode = resolve(cwd, path)?;
    if inode.inode_id() == 0 {
        return Err(mini_abi::EBUSY);
    }
    if !inode.is_dir() {
        return Err(mini_abi::ENOTDIR);
    }
    if !inode.ls().is_empty() {
        return Err(mini_abi::ENOTEMPTY);
    }
    if busy(inode.inode_id()) {
        return Err(mini_abi::EBUSY);
    }
    dir.remove_dir_checked(name).map_err(errno)
}

pub fn cwd_path(cwd: &Arc<Inode>, output: &mut [u8; 255]) -> Result<usize, isize> {
    depth(cwd)?;
    let mut node = cwd.clone();
    let mut begin = output.len();
    while node.inode_id() != 0 {
        let parent = node
            .inode_by_id(node.parent_id().map_err(errno)?)
            .map_err(errno)?;
        let name = parent
            .ls()
            .into_iter()
            .find(|name| {
                parent
                    .find(name)
                    .is_some_and(|entry| entry.inode_id() == node.inode_id())
            })
            .ok_or(mini_abi::EIO)?;
        begin = begin
            .checked_sub(name.len() + 1)
            .ok_or(mini_abi::ENAMETOOLONG)?;
        output[begin] = b'/';
        output[begin + 1..begin + 1 + name.len()].copy_from_slice(name.as_bytes());
        node = parent;
    }
    if begin == output.len() {
        begin -= 1;
        output[begin] = b'/';
    }
    let len = output.len() - begin;
    output.copy_within(begin.., 0);
    Ok(len)
}

pub fn directory_at(
    cwd: &Arc<Inode>,
    path: &str,
    start: usize,
    entries: &mut [mini_abi::DirEntryInfo],
) -> Result<usize, isize> {
    let dir = resolve(cwd, path)?;
    if !dir.is_dir() {
        return Err(mini_abi::ENOTDIR);
    }
    let mut count = 0;
    for name in dir.ls().iter().skip(start).take(entries.len()) {
        let inode = dir.find(name).ok_or(mini_abi::EIO)?;
        entries[count].name = [0; 32];
        entries[count].name[..name.len()].copy_from_slice(name.as_bytes());
        entries[count].kind = if inode.is_dir() { 2 } else { 1 };
        entries[count].size = if inode.is_dir() {
            0
        } else {
            inode.size() as u64
        };
        count += 1;
    }
    Ok(count)
}

pub fn read_program_at(cwd: &Arc<Inode>, name: &str) -> Result<Vec<u8>, isize> {
    let inode = match resolve(cwd, name) {
        Err(mini_abi::ENOENT) if !name.contains('/') => resolve(&root(), name)?,
        result => result?,
    };
    if inode.is_dir() {
        return Err(mini_abi::EISDIR);
    }
    read_inode_program(&inode)
}

fn read_inode_program(inode: &Inode) -> Result<Vec<u8>, isize> {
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
        return Err(mini_abi::EIO);
    }
    Ok(bytes)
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
    for name in names
        .iter()
        .filter(|name| root.find(name).is_some_and(|inode| !inode.is_dir()))
        .skip(start)
        .take(entries.len())
    {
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

// Weak registry establishes inode identity without keeping deleted files alive.
// A FileObject is shared by independent open descriptions; fd clones share the
// outer OpenFile instead. Drop never locks REGISTRY, avoiding recursive locks.
static REGISTRY: Mutex<[Option<Weak<FileObject>>; 128]> = Mutex::new([const { None }; 128]);
#[cfg(file_probe)]
static RECLAIMS: AtomicUsize = AtomicUsize::new(0);
struct FileObject {
    inode: Arc<Inode>,
    unlinked: AtomicBool,
}
impl Drop for FileObject {
    fn drop(&mut self) {
        if self.unlinked.load(Ordering::Relaxed) {
            // Inode ownership and directory detachment were already established.
            // Reclaim allocates no preparation vector and cannot run out of disk.
            self.inode.reclaim().expect("owned detached file inode");
            #[cfg(file_probe)]
            RECLAIMS.fetch_add(1, Ordering::Relaxed);
        }
    }
}
fn errno(error: FsError) -> isize {
    match error {
        FsError::NoSpace => mini_abi::ENOSPC,
        FsError::NoMemory => mini_abi::ENOMEM,
        FsError::NotFound => mini_abi::ENOENT,
        FsError::Invalid => mini_abi::EINVAL,
        FsError::Exists => mini_abi::EEXIST,
        FsError::NotDir => mini_abi::ENOTDIR,
        FsError::IsDir => mini_abi::EISDIR,
        FsError::NotEmpty => mini_abi::ENOTEMPTY,
        FsError::Corrupt => mini_abi::EIO,
    }
}
pub fn prune() {
    let mut entries = REGISTRY.lock();
    for slot in entries.iter_mut() {
        if slot.as_ref().is_some_and(|weak| weak.strong_count() == 0) {
            *slot = None;
        }
    }
}
fn logical_usage(
    root: &Arc<Inode>,
    entries: &[Option<Weak<FileObject>>; 128],
) -> Result<usize, isize> {
    let visible = tree_usage(root)?.1;
    Ok(visible
        + entries
            .iter()
            .flatten()
            .filter_map(Weak::upgrade)
            .filter(|file| file.unlinked.load(Ordering::Relaxed))
            .map(|file| file.inode.size())
            .sum::<usize>())
}

pub fn unlink(name: &str) -> Result<(), isize> {
    if !valid_name(name) {
        return Err(mini_abi::EINVAL);
    }
    let root = ROOT.lock().as_ref().ok_or(mini_abi::ENOENT)?.clone();
    unlink_from(&root, name)
}
pub fn unlink_at(cwd: &Arc<Inode>, path: &str) -> Result<(), isize> {
    let inode = resolve(cwd, path)?;
    if inode.is_dir() {
        return Err(mini_abi::EISDIR);
    }
    let (dir, name) = parent(cwd, path)?;
    unlink_from(&dir, name)
}
fn unlink_from(dir: &Arc<Inode>, name: &str) -> Result<(), isize> {
    prune();
    let entries = REGISTRY.lock();
    let inode = dir.find(name).ok_or(mini_abi::ENOENT)?;
    if inode.is_dir() {
        return Err(mini_abi::EISDIR);
    }
    let object = entries
        .iter()
        .flatten()
        .filter_map(Weak::upgrade)
        .find(|object| object.inode.inode_id() == inode.inode_id());
    dir.detach(name).map_err(errno)?;
    if let Some(object) = object {
        object.unlinked.store(true, Ordering::Relaxed);
    } else {
        inode.reclaim().map_err(errno)?;
        #[cfg(file_probe)]
        RECLAIMS.fetch_add(1, Ordering::Relaxed);
    }
    drop(entries);
    sync();
    Ok(())
}
pub fn statfs(file_fds: usize) -> Result<mini_abi::FsInfo, isize> {
    let root = ROOT.lock().as_ref().ok_or(mini_abi::ENOENT)?.clone();
    prune();
    let entries = REGISTRY.lock();
    let physical = root.space_info();
    let mut unlinked = 0;
    let mut descriptions = 0;
    for weak in entries.iter().flatten() {
        if let Some(file) = weak.upgrade() {
            descriptions += Arc::strong_count(&file) - 1;
            unlinked += usize::from(file.unlinked.load(Ordering::Relaxed));
        }
    }
    Ok(mini_abi::FsInfo {
        version: 1,
        struct_size: 112,
        block_size: BLOCK_SZ as u64,
        data_blocks: physical.data_blocks as u64,
        free_data_blocks: physical.free_data_blocks as u64,
        inodes: physical.inodes as u64,
        free_inodes: physical.free_inodes as u64,
        visible_files: root
            .ls()
            .iter()
            .filter(|name| root.find(name).is_some_and(|inode| !inode.is_dir()))
            .count() as u64,
        logical_bytes: logical_usage(&root, &entries)? as u64,
        quota_bytes: TOTAL_LIMIT as u64,
        file_limit_bytes: FILE_LIMIT as u64,
        unlinked_files: unlinked as u64,
        open_descriptions: descriptions as u64,
        open_file_fds: file_fds as u64,
    })
}
pub struct OpenFile {
    object: Arc<FileObject>,
    pub offset: usize,
    pub readable: bool,
    pub writable: bool,
    append: bool,
}
pub fn open(name: &str, flags: usize) -> Result<OpenFile, isize> {
    if !valid_name(name) {
        return Err(mini_abi::EINVAL);
    }
    open_at(&root(), name, flags)
}
pub fn open_at(cwd: &Arc<Inode>, path: &str, flags: usize) -> Result<OpenFile, isize> {
    validate_path(path)?;
    let (dir, name) = if path
        .split('/')
        .filter(|part| !part.is_empty())
        .next()
        .is_none()
    {
        return Err(mini_abi::EISDIR);
    } else {
        parent(cwd, path)?
    };
    let existing = match resolve(cwd, path) {
        Ok(inode) => Some(inode),
        Err(mini_abi::ENOENT) => None,
        Err(error) => return Err(error),
    };
    if existing.as_ref().is_some_and(|inode| inode.is_dir()) {
        return Err(mini_abi::EISDIR);
    }
    if existing.is_none() && path.ends_with('/') {
        return Err(mini_abi::ENOENT);
    }
    if existing.is_none() && !valid_name(name) {
        return Err(mini_abi::EINVAL);
    }
    let mode = flags & 3;
    let readable = mode == 0 || mode == 2;
    let writable = mode == 1 || mode == 2;
    if mode == 3
        || flags & !(3 | CREATE | TRUNCATE | APPEND) != 0
        || flags & (TRUNCATE | APPEND) != 0 && !writable
    {
        return Err(mini_abi::EINVAL);
    }
    let root = ROOT.lock().as_ref().ok_or(mini_abi::ENOENT)?.clone();
    prune();
    let mut entries = REGISTRY.lock();
    let shared = existing.as_ref().and_then(|inode| {
        entries
            .iter()
            .flatten()
            .filter_map(Weak::upgrade)
            .find(|object| object.inode.inode_id() == inode.inode_id())
    });
    let object = if let Some(object) = shared {
        object
    } else {
        // Reserve registry capacity before any create/truncate side effect.
        let slot = entries
            .iter_mut()
            .find(|slot| slot.is_none())
            .ok_or(mini_abi::ENFILE)?;
        let inode = match existing {
            Some(inode) => inode,
            None if flags & CREATE != 0 => {
                if tree_usage(&root)?.0 >= ENTRY_LIMIT {
                    return Err(mini_abi::ENOSPC);
                }
                dir.create_checked(name).map_err(errno)?
            }
            None => return Err(mini_abi::ENOENT),
        };
        let object = Arc::new(FileObject {
            inode,
            unlinked: AtomicBool::new(false),
        });
        *slot = Some(Arc::downgrade(&object));
        object
    };
    if flags & TRUNCATE != 0 {
        object.inode.try_clear().map_err(errno)?;
    }
    Ok(OpenFile {
        object,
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
        let size = self.object.inode.read_at(self.offset, bytes);
        self.offset += size;
        Ok(size)
    }
    pub fn write(&mut self, bytes: &[u8]) -> Result<usize, isize> {
        if !self.writable {
            return Err(mini_abi::EBADF);
        }
        let start = if self.append {
            self.object.inode.size()
        } else {
            self.offset
        };
        let end = start.checked_add(bytes.len()).ok_or(mini_abi::EINVAL)?;
        if end > FILE_LIMIT {
            return Err(mini_abi::ENOSPC);
        }
        if bytes.is_empty() {
            return Ok(0);
        }
        let old_size = self.object.inode.size();
        if end > old_size {
            let root = ROOT.lock().as_ref().ok_or(mini_abi::ENOENT)?.clone();
            let entries = REGISTRY.lock();
            if logical_usage(&root, &entries)? + end - old_size > TOTAL_LIMIT {
                return Err(mini_abi::ENOSPC);
            }
        }
        let size = self
            .object
            .inode
            .try_write_at(start, bytes)
            .map_err(errno)?;
        self.offset = start + size;
        Ok(size)
    }
    #[cfg(file_probe)]
    pub fn test_info(&self, operation: usize) -> isize {
        match operation {
            0 => self.object.inode.inode_id() as isize,
            2 => Arc::strong_count(&self.object) as isize,
            3 => self.object.unlinked.load(Ordering::Relaxed) as isize,
            _ => mini_abi::EINVAL,
        }
    }
}
#[cfg(file_probe)]
pub fn test_reclaims() -> isize {
    RECLAIMS.load(Ordering::Relaxed) as isize
}

#[cfg(test)]
mod tests {
    use super::*;
    use easy_fs::{BlockDevice, EasyFileSystem, BLOCK_SZ};
    use std::vec;
    static TEST_LOCK: Mutex<()> = Mutex::new(());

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
        let _serial = TEST_LOCK.lock();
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

        // Independent wrappers must retain one inode identity after detach.
        drop((file, read_only, write_only, _truncated, empty));
        prune();
        let baseline = statfs(0).unwrap();
        let mut old = open("held", CREATE | 2).unwrap();
        old.write(b"old").unwrap();
        let mut second = open("held", 0).unwrap();
        let old_id = old.object.inode.inode_id();
        unlink("held").unwrap();
        let held = statfs(2).unwrap();
        assert_eq!(held.logical_bytes, baseline.logical_bytes + 3);
        assert_eq!(held.unlinked_files, 1);
        assert_eq!(held.open_descriptions, 2);
        let mut new = open("held", CREATE | 2).unwrap();
        assert_ne!(new.object.inode.inode_id(), old_id);
        new.write(b"NEW").unwrap();
        assert_eq!(second.read(&mut bytes), Ok(3));
        assert_eq!(&bytes[..3], b"old");
        drop(old);
        assert_eq!(statfs(2).unwrap().unlinked_files, 1);
        drop(second);
        prune();
        assert_eq!(statfs(1).unwrap().unlinked_files, 0);
        assert_eq!(statfs(1).unwrap().logical_bytes, baseline.logical_bytes + 3);
        drop(new);
        unlink("held").unwrap();
        assert_eq!(statfs(0).unwrap(), baseline);
    }

    #[test]
    fn unlink_root_aliases_reject_directory_without_side_effects() {
        let _serial = TEST_LOCK.lock();
        let disk: Arc<dyn BlockDevice> =
            Arc::new(MemoryDisk(Mutex::new(vec![0; 32 * 1024 * 1024])));
        let fs = EasyFileSystem::create(disk, 65536, 1);
        *ROOT.lock() = Some(Arc::new(EasyFileSystem::root_inode(&fs)));
        let root = root();
        mkdir_at(&root, "a").unwrap();
        let cwd = resolve(&root, "a").unwrap();
        let before = statfs(0).unwrap();
        for path in ["/", "///", "/.", "/.."] {
            assert_eq!(unlink_at(&cwd, path), Err(mini_abi::EISDIR), "{path}");
            assert_eq!(statfs(0).unwrap(), before, "{path}");
            assert_eq!(resolve(&cwd, path).unwrap().inode_id(), 0);
            assert_eq!(rmdir_at(&cwd, "/", |_| false), Err(mini_abi::EBUSY));
            let mut name = [0; 255];
            let len = cwd_path(&cwd, &mut name).unwrap();
            assert_eq!(&name[..len], b"/a");
        }
        rmdir_at(&root, "a", |_| false).unwrap();
    }

    #[test]
    fn real_components_cwd_parent_and_full_tree_quota_accounting() {
        let _serial = TEST_LOCK.lock();
        let disk: Arc<dyn BlockDevice> =
            Arc::new(MemoryDisk(Mutex::new(vec![0; 32 * 1024 * 1024])));
        let fs = EasyFileSystem::create(disk, 65536, 1);
        *ROOT.lock() = Some(Arc::new(EasyFileSystem::root_inode(&fs)));
        let root = root();
        mkdir_at(&root, "a").unwrap();
        mkdir_at(&root, "a/b").unwrap();
        let a = resolve(&root, "a").unwrap();
        let b = resolve(&root, "a/b").unwrap();
        assert_eq!(resolve(&b, "..//./").unwrap().inode_id(), a.inode_id());
        assert_eq!(resolve(&root, "../../").unwrap().inode_id(), 0);
        let mut name = [0; 255];
        let len = cwd_path(&b, &mut name).unwrap();
        assert_eq!(&name[..len], b"/a/b");
        let mut file = open_at(&a, "file", CREATE | 2).unwrap();
        file.write(b"old").unwrap();
        for (path, errno) in [
            ("missing/../file", mini_abi::ENOENT),
            ("file/../file", mini_abi::ENOTDIR),
            ("file/child", mini_abi::ENOTDIR),
            ("file/", mini_abi::ENOTDIR),
        ] {
            assert!(matches!(open_at(&a,path,0),Err(e) if e==errno));
        }
        assert!(matches!(
            open_at(&root, "a", TRUNCATE | 1),
            Err(mini_abi::EISDIR)
        ));
        assert_eq!(mkdir_at(&a, "file/"), Err(mini_abi::ENOTDIR));
        assert_eq!(tree_usage(&root), Ok((3, 3)));
        assert_eq!(statfs(1).unwrap().visible_files, 0);
        unlink_at(&root, "/a/file").unwrap();
        assert_eq!(statfs(1).unwrap().logical_bytes, 3);
        assert_eq!(
            rmdir_at(&a, "b", |id| id == b.inode_id()),
            Err(mini_abi::EBUSY)
        );
        rmdir_at(&a, "b", |_| false).unwrap();
        let mut replacement = open_at(&a, "file", CREATE | 2).unwrap();
        replacement.write(b"new").unwrap();
        assert_eq!(statfs(2).unwrap().logical_bytes, 6);
        drop(file);
        prune();
        assert_eq!(statfs(1).unwrap().logical_bytes, 3);
        drop(replacement);
        unlink_at(&a, "file").unwrap();
        rmdir_at(&root, "a", |_| false).unwrap();
        assert_eq!(tree_usage(&root), Ok((0, 0)));
    }
}
