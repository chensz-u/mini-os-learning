//! Single-volume file API shared by the teaching kernel and ArceOS.
#![no_std]

extern crate alloc;
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use easy_fs::{BlockDevice, EasyFileSystem, FsError, Inode};
use spin::Mutex;

pub const BLOCKS: usize = 65536;
pub const FILE_LIMIT: usize = 1024 * 1024;
const TOTAL_LIMIT: usize = 24 * FILE_LIMIT;
const ENTRY_LIMIT: usize = 64;
const CREATE: usize = mini_abi::OPEN_CREATE;
const TRUNCATE: usize = mini_abi::OPEN_TRUNCATE;
const APPEND: usize = mini_abi::OPEN_APPEND;

static ROOT: Mutex<Option<Arc<Inode>>> = Mutex::new(None);

pub fn try_mount(disk: Arc<dyn BlockDevice>) -> Result<(), isize> {
    let filesystem = EasyFileSystem::open_checked(disk.clone(), valid_superblock).map_err(errno)?;
    let root = Arc::new(EasyFileSystem::root_inode(&filesystem));
    if let Some(tx) = disk.transactions() {
        let orphans = tx.orphans().map_err(errno)?;
        inspect_tree(&root, &orphans)?;
        // Validate every candidate before the first mutation. Process references
        // cannot survive a reboot. Each reclaim commits its own removal.
        for &id in orphans.iter().filter(|&&id| id != 0) {
            if disk.read_only() {
                return Err(mini_abi::EROFS);
            }
            let file = root.inode_by_id(id.into()).map_err(errno)?;
            if file.try_is_dir().map_err(errno)? || file.try_size().map_err(errno)? > FILE_LIMIT {
                return Err(mini_abi::EIO);
            }
        }
        for id in orphans.into_iter().filter(|&id| id != 0) {
            root.inode_by_id(id.into())
                .map_err(errno)?
                .reclaim()
                .map_err(errno)?;
        }
    } else {
        tree_usage(&root)?;
    }
    *ROOT.lock() = Some(root);
    Ok(())
}

fn valid_superblock(bytes: &[u8; easy_fs::BLOCK_SZ]) -> bool {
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
        if !node.try_is_dir().map_err(errno)? {
            return Err(mini_abi::EIO);
        }
    }
    Err(mini_abi::ENAMETOOLONG)
}

fn step(current: &Arc<Inode>, part: &str) -> Result<Arc<Inode>, isize> {
    if !current.try_is_dir().map_err(errno)? {
        return Err(mini_abi::ENOTDIR);
    }
    match part {
        "." => Ok(current.clone()),
        ".." => current
            .inode_by_id(current.parent_id().map_err(errno)?)
            .map_err(errno),
        _ => current
            .try_find(part)
            .map_err(errno)?
            .ok_or(mini_abi::ENOENT),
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
        if current.try_is_dir().map_err(errno)? {
            depth(&current)?;
        }
    }
    if path.ends_with('/') && !current.try_is_dir().map_err(errno)? {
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
            if !current.try_is_dir().map_err(errno)? {
                return Err(mini_abi::ENOTDIR);
            }
            return Ok((current, part));
        }
        current = step(&current, part)?;
        if current.try_is_dir().map_err(errno)? {
            depth(&current)?;
        }
    }
    Err(mini_abi::EBUSY)
}

/// Bounded tree walk, with real parent checks. Directories do not use logical quota.
fn tree_usage(root: &Arc<Inode>) -> Result<(usize, usize), isize> {
    inspect_tree(root, &[])
}

fn inspect_tree(root: &Arc<Inode>, orphans: &[u16]) -> Result<(usize, usize), isize> {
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
        if !dir.try_is_dir().map_err(errno)? || level > 8 || visited == seen.len() {
            return Err(mini_abi::EIO);
        }
        let id = dir.inode_id();
        if seen[..visited].contains(&id) {
            return Err(mini_abi::EIO);
        }
        seen[visited] = id;
        visited += 1;
        for name in dir.try_ls().map_err(errno)? {
            if !valid_name(&name) {
                return Err(mini_abi::EIO);
            }
            count += 1;
            if count > ENTRY_LIMIT {
                return Err(mini_abi::ENOSPC);
            }
            let child = dir.try_find(&name).map_err(errno)?.ok_or(mini_abi::EIO)?;
            if !orphans.is_empty() && orphans.contains(&(child.inode_id() as u16)) {
                return Err(mini_abi::EIO);
            }
            if child.try_is_dir().map_err(errno)? {
                if child.parent_id().map_err(errno)? != id {
                    return Err(mini_abi::EIO);
                }
                pending.push((child, level + 1));
            } else {
                let size = child.try_size().map_err(errno)?;
                if size > FILE_LIMIT {
                    return Err(mini_abi::ENOSPC);
                }
                bytes = bytes.checked_add(size).ok_or(mini_abi::EIO)?;
            }
        }
    }
    if bytes > TOTAL_LIMIT {
        return Err(mini_abi::ENOSPC);
    }
    Ok((count, bytes))
}

// Check the resolved directory's mount before dirtying metadata or publishing
// a writable handle. The device access mode is fixed for its entire lifetime.
fn require_writable(dir: &Inode) -> Result<(), isize> {
    if dir.read_only() {
        return Err(mini_abi::EROFS);
    }
    Ok(())
}

pub fn mkdir_at(cwd: &Arc<Inode>, path: &str) -> Result<(), isize> {
    let (dir, name) = parent(cwd, path)?;
    if !valid_name(name) {
        return Err(mini_abi::EINVAL);
    }
    if let Some(inode) = dir.try_find(name).map_err(errno)? {
        if path.ends_with('/') && !inode.try_is_dir().map_err(errno)? {
            return Err(mini_abi::ENOTDIR);
        }
        return Err(mini_abi::EEXIST);
    }
    require_writable(&dir)?;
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
    if !inode.try_is_dir().map_err(errno)? {
        return Err(mini_abi::ENOTDIR);
    }
    if !inode.try_ls().map_err(errno)?.is_empty() {
        return Err(mini_abi::ENOTEMPTY);
    }
    if busy(inode.inode_id()) {
        return Err(mini_abi::EBUSY);
    }
    require_writable(&dir)?;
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
        let mut found = None;
        for name in parent.try_ls().map_err(errno)? {
            let entry = parent
                .try_find(&name)
                .map_err(errno)?
                .ok_or(mini_abi::EIO)?;
            if entry.inode_id() == node.inode_id() {
                found = Some(name);
                break;
            }
        }
        let name = found.ok_or(mini_abi::EIO)?;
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

pub fn resolve_dir(cwd: &Arc<Inode>, path: &str) -> Result<Arc<Inode>, isize> {
    let inode = resolve(cwd, path)?;
    if !inode.try_is_dir().map_err(errno)? {
        return Err(mini_abi::ENOTDIR);
    }
    Ok(inode)
}

pub fn directory_at(
    cwd: &Arc<Inode>,
    path: &str,
    start: usize,
    entries: &mut [mini_abi::DirEntryInfo],
) -> Result<usize, isize> {
    let dir = resolve_dir(cwd, path)?;
    let mut count = 0;
    for name in dir
        .try_ls()
        .map_err(errno)?
        .iter()
        .skip(start)
        .take(entries.len())
    {
        let inode = dir.try_find(name).map_err(errno)?.ok_or(mini_abi::EIO)?;
        entries[count].name = [0; 32];
        entries[count].name[..name.len()].copy_from_slice(name.as_bytes());
        let is_dir = inode.try_is_dir().map_err(errno)?;
        entries[count].kind = if is_dir { 2 } else { 1 };
        entries[count].size = if is_dir {
            0
        } else {
            inode.try_size().map_err(errno)? as u64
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
    if inode.try_is_dir().map_err(errno)? {
        return Err(mini_abi::EISDIR);
    }
    read_inode_program(&inode)
}

fn read_inode_program(inode: &Inode) -> Result<Vec<u8>, isize> {
    let size = inode.try_size().map_err(errno)?;
    if size > FILE_LIMIT {
        return Err(mini_abi::EINVAL);
    }
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(size)
        .map_err(|_| mini_abi::ENOMEM)?;
    bytes.resize(size, 0);
    if inode.try_read_at(0, &mut bytes).map_err(errno)? != size {
        return Err(mini_abi::EIO);
    }
    #[cfg(feature = "mapped-pages")]
    overlay_program(inode, &mut bytes);
    Ok(bytes)
}

#[cfg(feature = "mapped-pages")]
fn overlay_program(inode: &Inode, bytes: &mut [u8]) {
    let file = REGISTRY
        .lock()
        .iter()
        .flatten()
        .filter_map(Weak::upgrade)
        .find(|object| object.inode.inode_id() == inode.inode_id());
    if let Some(file) = file {
        file.overlay(0, bytes);
    }
}

/// Read bounded ELF bytes; the loader validates the complete ELF structure.
pub fn read_program(name: &str) -> Result<Vec<u8>, isize> {
    if !valid_name(name) {
        return Err(mini_abi::EINVAL);
    }
    let root = ROOT.lock().as_ref().ok_or(mini_abi::ENOENT)?.clone();
    let inode = root
        .try_find(name)
        .map_err(errno)?
        .ok_or(mini_abi::ENOENT)?;
    let size = inode.try_size().map_err(errno)?;
    if size > FILE_LIMIT {
        return Err(mini_abi::EINVAL);
    }
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(size)
        .map_err(|_| mini_abi::ENOMEM)?;
    bytes.resize(size, 0);
    if inode.try_read_at(0, &mut bytes).map_err(errno)? != size {
        return Err(mini_abi::EINVAL);
    }
    #[cfg(feature = "mapped-pages")]
    overlay_program(&inode, &mut bytes);
    Ok(bytes)
}

pub fn directory(start: usize, entries: &mut [mini_abi::FileInfo]) -> Result<usize, isize> {
    let root = ROOT.lock().as_ref().ok_or(mini_abi::ENOENT)?.clone();
    let mut count = 0;
    let mut skip = start;
    for name in root.try_ls().map_err(errno)? {
        if count == entries.len() {
            break;
        }
        let inode = root.try_find(&name).map_err(errno)?.ok_or(mini_abi::EIO)?;
        if inode.try_is_dir().map_err(errno)? {
            continue;
        }
        if skip != 0 {
            skip -= 1;
            continue;
        }
        let entry = &mut entries[count];
        entry.name = [0; 32];
        entry.name[..name.len()].copy_from_slice(name.as_bytes());
        entry.size = inode.try_size().map_err(errno)?;
        count += 1;
    }
    Ok(count)
}

// Drop has no return channel. On this single mounted volume, surface a failed
// final reclamation at the next file close or sync, including session shutdown.
static DEFERRED_IO_ERROR: AtomicBool = AtomicBool::new(false);

pub fn check_close() -> Result<(), isize> {
    if DEFERRED_IO_ERROR.swap(false, Ordering::Relaxed) {
        return Err(mini_abi::EIO);
    }
    Ok(())
}

/// Report a final inode reclamation failure to this munmap without
/// consuming an earlier exit error. The single-hart process table lock
/// serializes this nonblocking scope with other file operations.
#[cfg(feature = "mapped-pages")]
pub fn release_mappings(release: impl FnOnce() -> Result<(), isize>) -> Result<(), isize> {
    let pending = DEFERRED_IO_ERROR.swap(false, Ordering::Relaxed);
    let result = release().and_then(|()| check_close());
    if pending {
        FileMapping::defer_error();
    }
    result
}

pub fn try_sync() -> Result<(), isize> {
    let pending = check_close();
    if let Some(root) = mounted_root() {
        root.sync().map_err(errno)?;
    } else {
        easy_fs::try_block_cache_sync_all().map_err(errno)?;
    }
    pending
}

// Weak registry establishes inode identity without keeping deleted files alive.
// A FileObject is shared by independent open descriptions; fd clones share the
// outer OpenFile instead. Drop never locks REGISTRY, avoiding recursive locks.
static REGISTRY: Mutex<[Option<Weak<FileObject>>; 128]> = Mutex::new([const { None }; 128]);
#[cfg(feature = "file-probe")]
static RECLAIMS: AtomicUsize = AtomicUsize::new(0);
/// The VM owns the resident pages. VFS only borrows the cache while copying
/// a completed read or reflecting bytes accepted by the block cache.
#[cfg(feature = "mapped-pages")]
pub trait MappedPages: core::any::Any + Send + Sync {
    fn overlay(&self, offset: usize, bytes: &mut [u8]);
    fn update(&self, offset: usize, bytes: &[u8], old_size: usize);
    fn writeback(&self) -> Result<(), isize>;
}

#[cfg(feature = "mapped-pages")]
impl FileObject {
    fn cache(&self) -> Option<Arc<dyn MappedPages>> {
        self.pages.lock().as_ref().and_then(Weak::upgrade)
    }
    fn overlay(&self, offset: usize, bytes: &mut [u8]) {
        if let Some(cache) = self.cache() {
            cache.overlay(offset, bytes);
        }
    }
}

struct FileObject {
    #[cfg(feature = "mapped-pages")]
    pages: Mutex<Option<Weak<dyn MappedPages>>>,
    inode: Arc<Inode>,
    // Mapping pins also hold the object, but are not open file descriptions.
    descriptions: AtomicUsize,
    unlinked: AtomicBool,
}
impl Drop for FileObject {
    fn drop(&mut self) {
        if self.unlinked.load(Ordering::Relaxed) {
            // Inode ownership and directory detachment were already established.
            // Reclaim allocates no preparation vector and cannot run out of disk.
            match self.inode.reclaim() {
                Ok(()) => {}
                Err(FsError::Io) => DEFERRED_IO_ERROR.store(true, Ordering::Relaxed),
                Err(error) => panic!("owned detached file inode: {:?}", error),
            }
            #[cfg(feature = "file-probe")]
            RECLAIMS.fetch_add(1, Ordering::Relaxed);
        }
    }
}
/// Use the same ABI translation during device recovery, mount and file calls.
pub fn errno(error: FsError) -> isize {
    match error {
        FsError::ReadOnly => mini_abi::EROFS,
        FsError::NoSpace => mini_abi::ENOSPC,
        FsError::NoMemory => mini_abi::ENOMEM,
        FsError::NotFound => mini_abi::ENOENT,
        FsError::Invalid => mini_abi::EINVAL,
        FsError::Exists => mini_abi::EEXIST,
        FsError::NotDir => mini_abi::ENOTDIR,
        FsError::IsDir => mini_abi::EISDIR,
        FsError::NotEmpty => mini_abi::ENOTEMPTY,
        FsError::Corrupt | FsError::Io => mini_abi::EIO,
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
    let mut bytes = tree_usage(root)?.1;
    for file in entries.iter().flatten().filter_map(Weak::upgrade) {
        if file.unlinked.load(Ordering::Relaxed) {
            bytes += file.inode.try_size().map_err(errno)?;
        }
    }
    Ok(bytes)
}

pub fn unlink(name: &str) -> Result<(), isize> {
    if !valid_name(name) {
        return Err(mini_abi::EINVAL);
    }
    let root = ROOT.lock().as_ref().ok_or(mini_abi::ENOENT)?.clone();
    unlink_from(&root, name)
}
pub fn unlink_at(cwd: &Arc<Inode>, path: &str) -> Result<(), isize> {
    let (dir, name) = parent(cwd, path)?;
    let inode = resolve(cwd, path)?;
    if inode.try_is_dir().map_err(errno)? {
        return Err(mini_abi::EISDIR);
    }
    unlink_from(&dir, name)
}
fn unlink_from(dir: &Arc<Inode>, name: &str) -> Result<(), isize> {
    prune();
    let entries = REGISTRY.lock();
    let inode = dir.try_find(name).map_err(errno)?.ok_or(mini_abi::ENOENT)?;
    if inode.try_is_dir().map_err(errno)? {
        return Err(mini_abi::EISDIR);
    }
    let object = entries
        .iter()
        .flatten()
        .filter_map(Weak::upgrade)
        .find(|object| object.inode.inode_id() == inode.inode_id());
    require_writable(dir)?;
    dir.detach_deferred(name).map_err(errno)?;
    if let Some(object) = object {
        object.unlinked.store(true, Ordering::Relaxed);
    } else {
        inode.reclaim().map_err(errno)?;
        #[cfg(feature = "file-probe")]
        RECLAIMS.fetch_add(1, Ordering::Relaxed);
    }
    drop(entries);
    try_sync()
}
pub fn statfs(file_fds: usize) -> Result<mini_abi::FsInfo, isize> {
    let root = ROOT.lock().as_ref().ok_or(mini_abi::ENOENT)?.clone();
    prune();
    let entries = REGISTRY.lock();
    let physical = root.try_space_info().map_err(errno)?;
    let mut unlinked = 0;
    let mut descriptions = 0;
    for weak in entries.iter().flatten() {
        if let Some(file) = weak.upgrade() {
            descriptions += file.descriptions.load(Ordering::Relaxed);
            unlinked += usize::from(file.unlinked.load(Ordering::Relaxed));
        }
    }
    let mut visible_files = 0;
    for name in root.try_ls().map_err(errno)? {
        let inode = root.try_find(&name).map_err(errno)?.ok_or(mini_abi::EIO)?;
        if !inode.try_is_dir().map_err(errno)? {
            visible_files += 1;
        }
    }
    Ok(mini_abi::FsInfo {
        version: 1,
        struct_size: 112,
        block_size: easy_fs::BLOCK_SZ as u64,
        data_blocks: physical.data_blocks as u64,
        free_data_blocks: physical.free_data_blocks as u64,
        inodes: physical.inodes as u64,
        free_inodes: physical.free_inodes as u64,
        visible_files,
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
    if let Some(inode) = &existing {
        if inode.try_is_dir().map_err(errno)? {
            return Err(mini_abi::EISDIR);
        }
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
    match &existing {
        None if flags & CREATE == 0 => return Err(mini_abi::ENOENT),
        None => require_writable(&dir)?,
        Some(_) if writable => require_writable(&dir)?,
        Some(_) => {}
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
            None => {
                if tree_usage(&root)?.0 >= ENTRY_LIMIT {
                    return Err(mini_abi::ENOSPC);
                }
                dir.create_checked(name).map_err(errno)?
            }
        };
        let object = Arc::new(FileObject {
            #[cfg(feature = "mapped-pages")]
            pages: Mutex::new(None),
            inode,
            descriptions: AtomicUsize::new(0),
            unlinked: AtomicBool::new(false),
        });
        *slot = Some(Arc::downgrade(&object));
        object
    };
    if flags & TRUNCATE != 0 {
        #[cfg(feature = "mapped-pages")]
        if object.cache().is_some() {
            return Err(mini_abi::EBUSY);
        }
        object.inode.try_clear().map_err(errno)?;
    }
    object.descriptions.fetch_add(1, Ordering::Relaxed);
    Ok(OpenFile {
        object,
        offset: 0,
        readable,
        writable,
        append: flags & APPEND != 0,
    })
}
impl Drop for OpenFile {
    fn drop(&mut self) {
        self.object.descriptions.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Keeps even an unlinked file alive without acquiring its descriptor lock.
/// A page fault may occur while that same descriptor is delivering a read.
#[derive(Clone)]
pub struct FileMapping(Arc<FileObject>, #[cfg(feature = "mapped-pages")] bool);

impl FileMapping {
    /// Compare identity even if a name has since been unlinked and recreated.
    pub fn same_file(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// On error discard the unpublished buffer, including any partial transfer.
    pub fn read_at(&self, offset: usize, bytes: &mut [u8]) -> Result<usize, isize> {
        offset.checked_add(bytes.len()).ok_or(mini_abi::EINVAL)?;
        let n = self.0.inode.try_read_at(offset, bytes).map_err(errno)?;
        #[cfg(feature = "mapped-pages")]
        self.0.overlay(offset, &mut bytes[..n]);
        Ok(n)
    }
}

#[cfg(feature = "mapped-pages")]
impl FileMapping {
    pub fn cache(&self) -> Option<Arc<dyn MappedPages>> {
        self.0.cache()
    }

    /// Single-hart process table exclusion serializes cache creation.
    pub fn attach(&self, cache: &Arc<dyn MappedPages>) {
        let mut slot = self.0.pages.lock();
        assert!(slot.as_ref().and_then(Weak::upgrade).is_none());
        *slot = Some(Arc::downgrade(cache));
    }
    pub fn detach_expired(&self) {
        self.0.pages.lock().take_if(|w| w.strong_count() == 0);
    }
    pub fn writable(&self) -> bool {
        self.1
    }

    /// A mapped store is confined to the current EOF. It consumes neither
    /// the description's cursor nor its append policy, and cannot extend quota.
    pub fn write_back(&self, offset: usize, bytes: &[u8]) -> Result<usize, isize> {
        if !self.1 {
            return Err(mini_abi::EBADF);
        }
        let size = self.0.inode.try_size().map_err(errno)?;
        let n = size.saturating_sub(offset).min(bytes.len());
        if n == 0 {
            return Err(mini_abi::EIO);
        }
        let done = self
            .0
            .inode
            .try_write_at(offset, &bytes[..n])
            .map_err(errno)?;
        if done != n {
            return Err(mini_abi::EIO);
        }
        Ok(n)
    }
    pub fn defer_error() {
        DEFERRED_IO_ERROR.store(true, Ordering::Relaxed);
    }
}

impl OpenFile {
    /// fsync works on existing opens, including write-only descriptors. Pin
    /// the cache briefly so the descriptor lock is released before writeback.
    #[cfg(feature = "mapped-pages")]
    pub fn mapped_pages(&self) -> Option<Arc<dyn MappedPages>> {
        self.object.cache()
    }

    pub fn stat(&self) -> Result<mini_abi::FileStat, isize> {
        Ok(mini_abi::FileStat {
            version: 1,
            inode: self.object.inode.inode_id() as u64,
            size_bytes: self.object.inode.try_size().map_err(errno)? as u64,
            links: u64::from(!self.object.unlinked.load(Ordering::Relaxed)),
        })
    }

    pub fn mapping(&self) -> Result<FileMapping, isize> {
        if !self.readable {
            return Err(mini_abi::EBADF);
        }
        Ok(FileMapping(
            self.object.clone(),
            #[cfg(feature = "mapped-pages")]
            self.writable,
        ))
    }

    pub fn readable(&self) -> bool {
        self.readable
    }
    pub fn writable(&self) -> bool {
        self.writable
    }
    pub fn read(&mut self, bytes: &mut [u8]) -> Result<usize, isize> {
        self.read_with(bytes, |_| Ok(()))
    }
    /// Commit the shared cursor only after the destination accepts the bytes.
    pub fn read_with(
        &mut self,
        bytes: &mut [u8],
        deliver: impl FnOnce(&[u8]) -> Result<(), isize>,
    ) -> Result<usize, isize> {
        if !self.readable {
            return Err(mini_abi::EBADF);
        }
        self.offset
            .checked_add(bytes.len())
            .ok_or(mini_abi::EINVAL)?;
        let size = self
            .object
            .inode
            .try_read_at(self.offset, bytes)
            .map_err(errno)?;
        #[cfg(feature = "mapped-pages")]
        self.object.overlay(self.offset, &mut bytes[..size]);
        deliver(&bytes[..size])?;
        self.offset += size;
        Ok(size)
    }
    pub fn write(&mut self, bytes: &[u8]) -> Result<usize, isize> {
        if !self.writable {
            return Err(mini_abi::EBADF);
        }
        let start = if self.append {
            self.object.inode.try_size().map_err(errno)?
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
        let old_size = self.object.inode.try_size().map_err(errno)?;
        if end > old_size {
            let root = ROOT.lock().as_ref().ok_or(mini_abi::ENOENT)?.clone();
            let entries = REGISTRY.lock();
            if logical_usage(&root, &entries)? + end - old_size > TOTAL_LIMIT {
                return Err(mini_abi::ENOSPC);
            }
        }
        // The block cache can accept data before the device reports EIO.
        // Reflect that prefix without advancing the cursor on a failed call.
        let size = self
            .object
            .inode
            .try_write_at_with(start, bytes, |_written| {
                #[cfg(feature = "mapped-pages")]
                if let Some(cache) = self.object.cache() {
                    cache.update(start, &bytes[.._written], old_size);
                }
            })
            .map_err(errno)?;
        self.offset = start + size;
        Ok(size)
    }
    #[cfg(feature = "file-probe")]
    pub fn test_info(&self, operation: usize) -> isize {
        match operation {
            0 => self.object.inode.inode_id() as isize,
            2 => Arc::strong_count(&self.object) as isize,
            3 => self.object.unlinked.load(Ordering::Relaxed) as isize,
            _ => mini_abi::EINVAL,
        }
    }
}
#[cfg(feature = "file-probe")]
pub fn test_reclaims() -> isize {
    RECLAIMS.load(Ordering::Relaxed) as isize
}

#[cfg(test)]
mod tests;
