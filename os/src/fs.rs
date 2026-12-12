//! A mounted easy-fs image; image creation belongs to the host packer.
extern crate alloc;
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;
#[cfg(file_probe)]
use core::sync::atomic::AtomicUsize;
use core::sync::atomic::{AtomicBool, Ordering};
use easy_fs::{BlockDevice, EasyFileSystem, FsError, Inode};
use spin::Mutex;

pub(crate) const BLOCKS: usize = 65536;
const FILE_LIMIT: usize = 1024 * 1024;
const TOTAL_LIMIT: usize = 24 * FILE_LIMIT;
const ENTRY_LIMIT: usize = 64;
const CREATE: usize = mini_abi::OPEN_CREATE;
const TRUNCATE: usize = mini_abi::OPEN_TRUNCATE;
const APPEND: usize = mini_abi::OPEN_APPEND;

static ROOT: Mutex<Option<Arc<Inode>>> = Mutex::new(None);

pub fn mount(disk: Arc<dyn BlockDevice>) -> bool {
    try_mount(disk).is_ok()
}

pub fn try_mount(disk: Arc<dyn BlockDevice>) -> Result<(), isize> {
    let filesystem = EasyFileSystem::open_checked(disk, valid_superblock).map_err(errno)?;
    let root = Arc::new(EasyFileSystem::root_inode(&filesystem));
    tree_usage(&root)?;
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
    Ok(bytes)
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

/// Write dirty easy-fs cache entries to the device. Device-level FLUSH belongs
/// to the platform adapter (ArceOS). The legacy driver uses writethrough.
pub fn sync() {
    try_sync().expect("infallible filesystem sync")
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

pub fn try_sync() -> Result<(), isize> {
    let pending = check_close();
    if mounted_root().is_some_and(|root| root.aborted()) {
        return Err(mini_abi::EIO);
    }
    easy_fs::try_block_cache_sync_all().map_err(errno)?;
    pending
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
            match self.inode.reclaim() {
                Ok(()) => {}
                Err(FsError::Io) => DEFERRED_IO_ERROR.store(true, Ordering::Relaxed),
                Err(error) => panic!("owned detached file inode: {:?}", error),
            }
            #[cfg(file_probe)]
            RECLAIMS.fetch_add(1, Ordering::Relaxed);
        }
    }
}
fn errno(error: FsError) -> isize {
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
        #[cfg(file_probe)]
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
            descriptions += Arc::strong_count(&file) - 1;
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
    use easy_fs::BLOCK_SZ;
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

    struct ReadFault {
        disk: Arc<dyn BlockDevice>,
        after: Mutex<Option<usize>>,
    }
    impl BlockDevice for ReadFault {
        fn read_block(&self, id: usize, bytes: &mut [u8]) {
            self.disk.read_block(id, bytes);
        }
        fn try_read_block(&self, id: usize, bytes: &mut [u8]) -> Result<(), FsError> {
            let mut after = self.after.lock();
            if let Some(left) = *after {
                *after = left.checked_sub(1);
                if left == 0 {
                    bytes.fill(0xe5);
                    return Err(FsError::Io);
                }
            }
            self.read_block(id, bytes);
            Ok(())
        }
        fn write_block(&self, id: usize, bytes: &[u8]) {
            self.disk.write_block(id, bytes);
        }
    }

    #[test]
    fn failed_mount_keeps_the_previous_root_and_can_retry() {
        let _serial = TEST_LOCK.lock();
        let disk: Arc<dyn BlockDevice> =
            Arc::new(MemoryDisk(Mutex::new(vec![0; BLOCKS * BLOCK_SZ])));
        let fs = EasyFileSystem::create(disk.clone(), BLOCKS as u32, 1);
        EasyFileSystem::root_inode(&fs)
            .create_checked("visible")
            .unwrap();
        sync();
        assert!(mount(disk.clone()));
        // A cold non-empty root must read the superblock, root inode and directory.
        for after in 0..3 {
            let previous = root();
            let fault = Arc::new(ReadFault {
                disk: disk.clone(),
                after: Mutex::new(Some(after)),
            });
            assert_eq!(
                try_mount(fault.clone()),
                Err(mini_abi::EIO),
                "after={after}"
            );
            assert_eq!(*fault.after.lock(), None);
            assert!(Arc::ptr_eq(&root(), &previous));
            assert!(mount(fault));
            assert!(open("visible", 0).is_ok());
        }
    }

    #[test]
    fn failed_sector_never_reaches_copyout_or_advances_the_cursor() {
        let _serial = TEST_LOCK.lock();
        let disk: Arc<dyn BlockDevice> =
            Arc::new(MemoryDisk(Mutex::new(vec![0; BLOCKS * BLOCK_SZ])));
        let fs = EasyFileSystem::create(disk.clone(), BLOCKS as u32, 1);
        let inode = EasyFileSystem::root_inode(&fs)
            .create_checked("data")
            .unwrap();
        let mut data = vec![0; 158 * BLOCK_SZ];
        for (i, block) in data.chunks_mut(BLOCK_SZ).enumerate() {
            block.fill(i as u8);
        }
        inode.try_write_at(0, &data).unwrap();
        sync();
        // New device identities give each attempt a cold data/index cache.
        // Exercise each level plus failure after copying the first sector.
        for (first, levels) in [(0, 0), (28, 1), (156, 2)] {
            for after in 0..=levels + 1 {
                let fault = Arc::new(ReadFault {
                    disk: disk.clone(),
                    after: Mutex::new(None),
                });
                assert!(mount(fault.clone()));
                let mut file = open("data", 0).unwrap();
                let offset = first * BLOCK_SZ;
                file.offset = offset;
                let mut scratch = [0; BLOCK_SZ + 1];
                *fault.after.lock() = Some(after);
                let mut delivered = false;
                let result = file.read_with(&mut scratch, |_| {
                    delivered = true;
                    Ok(())
                });
                assert_eq!(result, Err(mini_abi::EIO), "first={first} after={after}");
                assert_eq!(*fault.after.lock(), None);
                assert!(!delivered);
                assert_eq!(file.offset, offset);
                assert_eq!(file.read(&mut scratch), Ok(scratch.len()));
                assert_eq!(scratch, data[offset..offset + scratch.len()]);
                assert_eq!(file.offset, offset + scratch.len());
            }
        }
    }

    struct WriteFault {
        disk: Arc<dyn BlockDevice>,
        failed: AtomicBool,
    }
    impl BlockDevice for WriteFault {
        fn read_block(&self, id: usize, bytes: &mut [u8]) {
            self.disk.read_block(id, bytes);
        }
        fn write_block(&self, id: usize, bytes: &[u8]) {
            self.disk.write_block(id, bytes);
        }
        fn try_write_block(&self, id: usize, bytes: &[u8]) -> Result<(), FsError> {
            if self.failed.load(Ordering::Relaxed) {
                return Err(FsError::Io);
            }
            self.write_block(id, bytes);
            Ok(())
        }
    }

    #[test]
    fn writeback_error_preserves_cursor_and_detached_inode_ownership() {
        let _serial = TEST_LOCK.lock();
        let disk: Arc<dyn BlockDevice> =
            Arc::new(MemoryDisk(Mutex::new(vec![0; BLOCKS * BLOCK_SZ])));
        EasyFileSystem::create(disk.clone(), BLOCKS as u32, 1);
        let fault = Arc::new(WriteFault {
            disk: disk.clone(),
            failed: AtomicBool::new(false),
        });
        assert!(mount(fault.clone()));
        // Warm the reusable root directory entry before comparing space.
        drop(open("warm", 1 | CREATE).unwrap());
        unlink("warm").unwrap();
        let baseline = statfs(0).unwrap();
        let mut file = open("data", 2 | CREATE).unwrap();
        assert_eq!(file.write(b"abc"), Ok(3));
        fault.failed.store(true, Ordering::Relaxed);
        assert_eq!(file.write(b"d"), Err(mini_abi::EIO));
        assert_eq!(file.offset, 3);
        assert_eq!(try_sync(), Err(mini_abi::EIO));
        fault.failed.store(false, Ordering::Relaxed);
        try_sync().unwrap();
        drop(file);
        assert!(mount(Arc::new(ReadOnlyDisk(disk.clone()))));
        let mut data = [0; 4];
        assert_eq!(open("data", 0).unwrap().read(&mut data), Ok(4));
        assert_eq!(data, *b"abcd");

        assert!(mount(fault.clone()));
        let file = open("data", 0).unwrap();
        fault.failed.store(true, Ordering::Relaxed);
        assert_eq!(unlink("data"), Err(mini_abi::EIO));
        assert!(file.object.unlinked.load(Ordering::Relaxed));
        assert_eq!(check_close(), Ok(()));
        drop(file);
        fault.failed.store(false, Ordering::Relaxed);
        assert_eq!(check_close(), Err(mini_abi::EIO));
        assert_eq!(check_close(), Ok(()));
        try_sync().unwrap();
        assert!(mount(disk));
        assert!(matches!(open("data", 0), Err(mini_abi::ENOENT)));
        assert_eq!(statfs(0).unwrap(), baseline);
    }

    #[test]
    fn interrupted_clear_aborts_only_the_affected_mount() {
        let _serial = TEST_LOCK.lock();
        let disk: Arc<dyn BlockDevice> =
            Arc::new(MemoryDisk(Mutex::new(vec![0; BLOCKS * BLOCK_SZ])));
        EasyFileSystem::create(disk.clone(), BLOCKS as u32, 1);
        let fault = Arc::new(WriteFault {
            disk: disk.clone(),
            failed: AtomicBool::new(false),
        });
        assert!(mount(fault.clone()));
        let mut file = open("large", CREATE | 2).unwrap();
        let data = [73; 40 * BLOCK_SZ];
        file.write(&data).unwrap();
        let mounted = root();
        fault.failed.store(true, Ordering::Relaxed);
        assert!(matches!(open("large", TRUNCATE | 1), Err(mini_abi::EIO)));
        fault.failed.store(false, Ordering::Relaxed);
        assert!(mounted.aborted());
        assert_eq!(try_sync(), Err(mini_abi::EIO));
        assert!(matches!(open("large", 0), Err(mini_abi::EIO)));
        assert_eq!(file.write(b"x"), Err(mini_abi::EIO));
        assert_eq!(file.read(&mut [0; 1]), Err(mini_abi::EIO));
        assert_eq!(statfs(1), Err(mini_abi::EIO));
        drop(file);
        // This fixture failed the *first* device write. A fresh mount sees
        // the pre-test bytes. Later failures need not preserve the disk.
        assert!(mount(disk));
        let mut bytes = [0; 40 * BLOCK_SZ];
        open("large", 0).unwrap().read(&mut bytes).unwrap();
        assert_eq!(bytes, data);
        assert!(mounted.aborted());
        assert!(!root().aborted());
    }

    struct ReadOnlyDisk(Arc<dyn BlockDevice>);
    impl BlockDevice for ReadOnlyDisk {
        fn read_only(&self) -> bool {
            true
        }
        fn read_block(&self, id: usize, bytes: &mut [u8]) {
            self.0.read_block(id, bytes)
        }
        fn write_block(&self, _: usize, _: &[u8]) {
            panic!("read-only operation reached device write");
        }
    }

    #[test]
    fn read_only_mount_rejects_mutations_before_cache_or_handle_changes() {
        let _serial = TEST_LOCK.lock();
        let disk: Arc<dyn BlockDevice> =
            Arc::new(MemoryDisk(Mutex::new(vec![0; 32 * 1024 * 1024])));
        let fs = EasyFileSystem::create(disk.clone(), BLOCKS as u32, 1);
        let seed = EasyFileSystem::root_inode(&fs);
        seed.mkdir_checked("empty").unwrap();
        seed.create_checked("note")
            .unwrap()
            .try_write_at(0, b"abc")
            .unwrap();
        sync();
        assert!(mount(Arc::new(ReadOnlyDisk(disk.clone()))));
        let cwd = root();
        let before = statfs(0).unwrap();
        let mut file = open("note", CREATE).unwrap();
        for flags in [1, 2, 1 | TRUNCATE, 2 | APPEND, 1 | CREATE | TRUNCATE] {
            assert!(matches!(open("note", flags), Err(-30)), "flags={flags}");
        }
        assert!(matches!(open("new", CREATE), Err(-30)));
        assert!(matches!(open("new", 1), Err(mini_abi::ENOENT)));
        assert!(matches!(open("note", TRUNCATE), Err(mini_abi::EINVAL)));
        assert_eq!(mkdir_at(&cwd, "empty/new"), Err(-30));
        assert_eq!(rmdir_at(&cwd, "empty", |_| false), Err(-30));
        assert_eq!(unlink_at(&cwd, "note"), Err(-30));
        assert_eq!(file.write(b"x"), Err(mini_abi::EBADF));
        let mut data = [0; 3];
        assert_eq!(file.read(&mut data), Ok(3));
        assert_eq!(data, *b"abc");
        drop(file);
        sync();
        assert_eq!(statfs(0).unwrap(), before);
        assert!(mount(disk));
        assert_eq!(open("note", 1 | APPEND).unwrap().write(b"d"), Ok(1));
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
        assert_eq!(
            read_only.read_with(&mut bytes, |data| {
                assert_eq!(data, b"persistent note");
                Err(mini_abi::ENOMEM)
            }),
            Err(mini_abi::ENOMEM)
        );
        assert_eq!(read_only.offset, 0);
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
