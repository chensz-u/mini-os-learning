use super::{
    block_cache::mutation_cache, try_block_cache_sync_all, try_get_block_cache, BlockDevice,
    DirEntry, DiskInode, DiskInodeType, EasyFileSystem, FsError, SpaceInfo, BLOCK_SZ, DIRENT_SZ,
};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use spin::{Mutex, MutexGuard};
/// Virtual filesystem layer over easy-fs
pub struct Inode {
    block_id: usize,
    block_offset: usize,
    fs: Arc<Mutex<EasyFileSystem>>,
    block_device: Arc<dyn BlockDevice>,
}

impl Inode {
    /// Whether the backing device was opened read-only.
    pub fn read_only(&self) -> bool {
        self.block_device.read_only()
    }

    /// Create a vfs inode
    pub fn new(
        block_id: u32,
        block_offset: usize,
        fs: Arc<Mutex<EasyFileSystem>>,
        block_device: Arc<dyn BlockDevice>,
    ) -> Self {
        Self {
            block_id: block_id as usize,
            block_offset,
            fs,
            block_device,
        }
    }
    /// A failed metadata commit may have exposed only part of an update.
    pub fn aborted(&self) -> bool {
        self.fs.lock().aborted || self.journal_failed()
    }

    fn journal_failed(&self) -> bool {
        self.block_device
            .transactions()
            .is_some_and(|tx| tx.failed())
    }

    // Called while holding this filesystem's lock. A cache miss, even
    // one that evicts a dirty block, must never commit a partial update.
    fn writeback(&self) -> Result<(), FsError> {
        try_block_cache_sync_all()?;
        if let Some(tx) = self.block_device.transactions() {
            tx.commit()?;
        }
        Ok(())
    }

    /// Finish an update whose publication was deferred to the file layer.
    pub fn sync(&self) -> Result<(), FsError> {
        let _guard = self.lock_fs()?;
        self.writeback()
    }

    fn lock_fs(&self) -> Result<MutexGuard<'_, EasyFileSystem>, FsError> {
        let fs = self.fs.lock();
        if fs.aborted || self.journal_failed() {
            return Err(FsError::Io);
        }
        Ok(fs)
    }

    // Keep commit errors distinct from writeback errors. A complete cache
    // image can be synced again. Interrupted metadata must never be reused.
    fn mutate<V>(
        &self,
        fs: &mut EasyFileSystem,
        update: impl FnOnce(&mut EasyFileSystem) -> Result<V, FsError>,
    ) -> Result<V, FsError> {
        if self.read_only() {
            return Err(FsError::ReadOnly);
        }
        let result = update(fs);
        if matches!(result, Err(FsError::Io)) {
            fs.aborted = true;
            crate::block_cache::discard_device(&self.block_device);
        }
        result
    }

    fn read_disk_inode<V>(
        &self,
        f: impl FnOnce(&DiskInode) -> Result<V, FsError>,
    ) -> Result<V, FsError> {
        try_get_block_cache(self.block_id, self.block_device.clone())?
            .lock()
            .read(self.block_offset, f)
    }
    /// Call a function over a disk inode to modify it
    fn modify_disk_inode<V>(
        &self,
        f: impl FnOnce(&mut DiskInode) -> Result<V, FsError>,
    ) -> Result<V, FsError> {
        mutation_cache(self.block_id, Arc::clone(&self.block_device))?
            .lock()
            .modify(self.block_offset, f)
    }
    fn entry(&self, inode: &DiskInode, slot: usize) -> Result<DirEntry, FsError> {
        let mut entry = DirEntry::empty();
        if inode.try_read_at(slot * DIRENT_SZ, entry.as_bytes_mut(), &self.block_device)?
            != DIRENT_SZ
        {
            return Err(FsError::Corrupt);
        }
        Ok(entry)
    }

    fn find_entry(&self, name: &str, inode: &DiskInode) -> Result<Option<(u32, usize)>, FsError> {
        if !inode.is_dir() {
            return Err(FsError::NotDir);
        }
        for slot in 0..inode.size as usize / DIRENT_SZ {
            let entry = self.entry(inode, slot)?;
            if !entry.name().is_empty() && entry.name() != ".." && entry.name() == name {
                return Ok(Some((entry.inode_number(), slot)));
            }
        }
        Ok(None)
    }

    /// Find inode under current inode by name.
    pub fn find(&self, name: &str) -> Option<Arc<Inode>> {
        self.try_find(name).expect("infallible lookup")
    }

    /// Distinguish an absent name from an unreadable directory.
    pub fn try_find(&self, name: &str) -> Result<Option<Arc<Inode>>, FsError> {
        let fs = self.lock_fs()?;
        self.read_disk_inode(|inode| {
            if !inode.is_dir() || name == "." || name == ".." {
                return Ok(None);
            }
            let Some((id, _)) = self.find_entry(name, inode)? else {
                return Ok(None);
            };
            let (block, offset) = fs.get_disk_inode_pos(id);
            Ok(Some(Arc::new(Self::new(
                block,
                offset,
                self.fs.clone(),
                self.block_device.clone(),
            ))))
        })
    }
    /// Stable identity within this mounted filesystem.
    pub fn inode_id(&self) -> u32 {
        self.fs.lock().inode_id(self.block_id, self.block_offset)
    }
    /// Whether this inode represents a directory.
    pub fn is_dir(&self) -> bool {
        self.try_is_dir().expect("infallible inode type")
    }
    /// Read the type without treating an unreadable inode as a regular file.
    pub fn try_is_dir(&self) -> Result<bool, FsError> {
        let _fs = self.lock_fs()?;
        self.read_disk_inode(|inode| Ok(inode.is_dir()))
    }
    fn inode_locked(&self, id: u32, fs: &EasyFileSystem) -> Result<Arc<Inode>, FsError> {
        if !fs
            .inode_bitmap
            .try_contains(&self.block_device, id as usize)?
        {
            return Err(FsError::Corrupt);
        }
        let (block, offset) = fs.get_disk_inode_pos(id);
        Ok(Arc::new(Self::new(
            block,
            offset,
            self.fs.clone(),
            self.block_device.clone(),
        )))
    }
    /// Recover an allocated inode in this mounted filesystem by persistent identity.
    pub fn inode_by_id(&self, id: u32) -> Result<Arc<Inode>, FsError> {
        let fs = self.lock_fs()?;
        self.inode_locked(id, &fs)
    }
    /// Read the persisted parent; the legacy root inode is its own parent.
    pub fn parent_id(&self) -> Result<u32, FsError> {
        let fs = self.lock_fs()?;
        let id = fs.inode_id(self.block_id, self.block_offset);
        let parent = self.read_disk_inode(|inode| {
            if !inode.is_dir() {
                return Err(FsError::NotDir);
            }
            if id == 0 {
                return Ok(0);
            }
            let entry = self.entry(inode, 0)?;
            if entry.name() != ".." {
                return Err(FsError::Corrupt);
            }
            Ok(entry.inode_number())
        })?;
        if parent == id && id != 0 {
            return Err(FsError::Corrupt);
        }
        let inode = self.inode_locked(parent, &fs)?;
        if !inode.read_disk_inode(|inode| Ok(inode.is_dir()))? {
            return Err(FsError::Corrupt);
        }
        Ok(parent)
    }
    /// Exact physical allocation statistics.
    pub fn space_info(&self) -> SpaceInfo {
        self.try_space_info().expect("infallible bitmap read")
    }
    /// Read allocation counters or report the first failed bitmap read.
    pub fn try_space_info(&self) -> Result<SpaceInfo, FsError> {
        self.lock_fs()?.try_space_info()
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
    fn increase_size(
        &self,
        new_size: u32,
        inode: &mut DiskInode,
        fs: &mut EasyFileSystem,
    ) -> Result<(), FsError> {
        if new_size <= inode.size {
            return Ok(());
        }
        let needed = inode.blocks_num_needed(new_size) as usize;
        let mut blocks = Vec::new();
        blocks
            .try_reserve_exact(needed)
            .map_err(|_| FsError::NoMemory)?;
        for _ in 0..needed {
            match fs.try_alloc_data() {
                Ok(block) => blocks.push(block),
                // The mutation boundary will quarantine this mount. Do not
                // issue further writes through an uncertain allocation map.
                Err(FsError::Io) => return Err(FsError::Io),
                Err(error) => {
                    for block in blocks {
                        fs.dealloc_data(block)?;
                    }
                    return Err(error);
                }
            }
        }
        inode.increase_size(new_size, blocks, &self.block_device)
    }
    /// Create a file with atomic allocation failure and reusable directory slots.
    pub fn create_checked(&self, name: &str) -> Result<Arc<Inode>, FsError> {
        self.create_kind(name, DiskInodeType::File)
    }
    /// Create a directory with its persistent parent before publishing its name.
    pub fn mkdir_checked(&self, name: &str) -> Result<Arc<Inode>, FsError> {
        self.create_kind(name, DiskInodeType::Directory)
    }
    fn create_kind(&self, name: &str, kind: DiskInodeType) -> Result<Arc<Inode>, FsError> {
        if !Self::valid_name(name) {
            return Err(FsError::Invalid);
        }
        let mut fs = self.lock_fs()?;
        let slot = self.read_disk_inode(|inode| {
            if !inode.is_dir() {
                return Err(FsError::NotDir);
            }
            if self.find_entry(name, inode)?.is_some() {
                return Err(FsError::Exists);
            }
            let count = inode.size as usize / DIRENT_SZ;
            for i in 0..count {
                if self.entry(inode, i)?.name().is_empty() {
                    return Ok(i);
                }
            }
            Ok(count)
        })?;
        let child = self.mutate(&mut fs, |fs| {
            let id = fs.try_alloc_inode()?;
            let (block, offset) = fs.get_disk_inode_pos(id);
            let child = Arc::new(Self::new(
                block,
                offset,
                self.fs.clone(),
                self.block_device.clone(),
            ));
            // Never lock child and parent inode caches simultaneously: their inode
            // records commonly share the same physical cache block.
            let parent_id = fs.inode_id(self.block_id, self.block_offset);
            let prepared = child.modify_disk_inode(|inode| {
                inode.initialize(kind);
                if inode.is_dir() {
                    self.increase_size(DIRENT_SZ as u32, inode, fs)?;
                    inode.write_at(
                        0,
                        DirEntry::new("..", parent_id).as_bytes(),
                        &self.block_device,
                    )?;
                }
                Ok(())
            });
            if let Err(error) = prepared {
                if error == FsError::Io {
                    return Err(error);
                }
                fs.dealloc_inode(id)?;
                return Err(error);
            }
            let result = self.modify_disk_inode(|root| {
                self.increase_size(((slot + 1) * DIRENT_SZ) as u32, root, fs)
            });
            if let Err(error) = result {
                if error == FsError::Io {
                    return Err(error);
                }
                child.modify_disk_inode(|inode| {
                    inode.clear_with(&self.block_device, |block| fs.dealloc_data(block))
                })?;
                fs.dealloc_inode(id)?;
                return Err(error);
            }
            self.modify_disk_inode(|root| {
                root.write_at(
                    slot * DIRENT_SZ,
                    DirEntry::new(name, id).as_bytes(),
                    &self.block_device,
                )?;
                Ok(())
            })?;
            Ok(child)
        })?;
        self.writeback()?;
        Ok(child)
    }
    /// Source-compatible fallible file creation wrapper.
    pub fn create(&self, name: &str) -> Option<Arc<Inode>> {
        self.create_checked(name).ok()
    }
    /// Remove a name while retaining its inode and every data block.
    pub fn detach(&self, name: &str) -> Result<Arc<Inode>, FsError> {
        let child = self.detach_deferred(name)?;
        self.sync()?;
        Ok(child)
    }
    /// Detach in cache. The caller must transfer ownership of the detached
    /// inode before requesting writeback, even if that writeback later fails.
    pub fn detach_deferred(&self, name: &str) -> Result<Arc<Inode>, FsError> {
        if !Self::valid_name(name) {
            return Err(FsError::Invalid);
        }
        let mut fs = self.lock_fs()?;
        let (id, slot) =
            self.read_disk_inode(|root| self.find_entry(name, root)?.ok_or(FsError::NotFound))?;
        let child = self.inode_locked(id, &fs)?;
        if child.read_disk_inode(|inode| Ok(inode.is_dir()))? {
            return Err(FsError::IsDir);
        }
        // Persist the detached identity and directory change in the same commit.
        self.mutate(&mut fs, |_| {
            if let Some(tx) = self.block_device.transactions() {
                tx.set_orphan(id, true)?;
            }
            self.modify_disk_inode(|root| {
                root.write_at(
                    slot * DIRENT_SZ,
                    DirEntry::empty().as_bytes(),
                    &self.block_device,
                )
            })
        })?;
        Ok(child)
    }
    /// List inodes under current inode.
    pub fn ls(&self) -> Vec<String> {
        self.try_ls().expect("infallible directory listing")
    }
    /// Discard a partial listing when a directory sector cannot be read.
    pub fn try_ls(&self) -> Result<Vec<String>, FsError> {
        let _fs = self.lock_fs()?;
        self.read_disk_inode(|inode| {
            let mut names = Vec::new();
            if inode.is_dir() {
                for slot in 0..inode.size as usize / DIRENT_SZ {
                    let entry = self.entry(inode, slot)?;
                    if !entry.name().is_empty() && entry.name() != ".." {
                        names.push(String::from(entry.name()));
                    }
                }
            }
            Ok(names)
        })
    }
    /// Return the logical file size for bounded allocation checks.
    pub fn size(&self) -> usize {
        self.try_size().expect("infallible inode size")
    }
    /// Return a read error instead of fabricating an empty file.
    pub fn try_size(&self) -> Result<usize, FsError> {
        let _fs = self.lock_fs()?;
        self.read_disk_inode(|inode| Ok(inode.size as usize))
    }
    /// Read data from current inode.
    pub fn read_at(&self, offset: usize, buf: &mut [u8]) -> usize {
        self.try_read_at(offset, buf).expect("infallible file read")
    }
    /// Read a file range, reporting device failure even after a partial transfer.
    /// Discard the caller's scratch buffer if this returns an error.
    pub fn try_read_at(&self, offset: usize, buf: &mut [u8]) -> Result<usize, FsError> {
        let _fs = self.lock_fs()?;
        self.read_disk_inode(|inode| inode.try_read_at(offset, buf, &self.block_device))
    }
    /// Write atomically with respect to allocation failures.
    pub fn try_write_at(&self, offset: usize, buf: &[u8]) -> Result<usize, FsError> {
        self.try_write_at_with(offset, buf, |_| {})
    }

    /// Report bytes accepted by the cache even if the later writeback failed.
    /// An incomplete mutation or an empty write never calls `accepted`.
    /// The callback runs outside the filesystem lock. Callers sharing a second
    /// cache must serialize the entire operation, including this notification.
    pub fn try_write_at_with(
        &self,
        offset: usize,
        buf: &[u8],
        accepted: impl FnOnce(usize),
    ) -> Result<usize, FsError> {
        if buf.is_empty() {
            return Ok(0);
        }
        let end = offset
            .checked_add(buf.len())
            .filter(|n| *n <= (28 + 128 + 128 * 128) * BLOCK_SZ)
            .ok_or(FsError::Invalid)?;
        let mut fs = self.lock_fs()?;
        let written = self.mutate(&mut fs, |fs| {
            self.modify_disk_inode(|inode| {
                if !inode.is_file() {
                    return Err(FsError::IsDir);
                }
                self.increase_size(end as u32, inode, fs)?;
                inode.write_at(offset, buf, &self.block_device)
            })
        })?;
        let result = self.writeback();
        drop(fs);
        accepted(written);
        result?;
        Ok(written)
    }
    /// Source-compatible wrapper. A writeback failure may follow a cache
    /// change. Use try_write_at when the distinction matters.
    pub fn write_at(&self, offset: usize, buf: &[u8]) -> usize {
        self.try_write_at(offset, buf).unwrap_or(0)
    }
    fn clear_locked(&self, fs: &mut EasyFileSystem) -> Result<(), FsError> {
        self.modify_disk_inode(|inode| {
            if !inode.is_file() {
                return Err(FsError::IsDir);
            }
            inode.clear_with(&self.block_device, |block| fs.dealloc_data(block))
        })
    }
    /// Truncate a file using no temporary block vector.
    pub fn try_clear(&self) -> Result<(), FsError> {
        let mut fs = self.lock_fs()?;
        self.mutate(&mut fs, |fs| self.clear_locked(fs))?;
        self.writeback()?;
        Ok(())
    }
    /// Source-compatible truncation wrapper.
    pub fn clear(&self) {
        let _ = self.try_clear();
    }
    /// Release an already detached file. Caller must ensure all handles are gone.
    pub fn reclaim(&self) -> Result<(), FsError> {
        let mut fs = self.lock_fs()?;
        let id = fs.inode_id(self.block_id, self.block_offset);
        if id == 0 {
            return Err(FsError::Invalid);
        }
        self.mutate(&mut fs, |fs| {
            self.clear_locked(fs)?;
            if let Some(tx) = self.block_device.transactions() {
                // Clearing has already started. Any mismatch must abort this mount.
                tx.set_orphan(id, false).map_err(|_| FsError::Io)?;
            }
            fs.dealloc_inode(id)
        })?;
        self.writeback()?;
        Ok(())
    }
    /// Remove and reclaim an empty directory. Caller must exclude live cwd users.
    pub fn remove_dir_checked(&self, name: &str) -> Result<(), FsError> {
        if !Self::valid_name(name) {
            return Err(FsError::Invalid);
        }
        let mut fs = self.lock_fs()?;
        let (id, slot) =
            self.read_disk_inode(|inode| self.find_entry(name, inode)?.ok_or(FsError::NotFound))?;
        if id == 0 {
            return Err(FsError::Invalid);
        }
        let child = self.inode_locked(id, &fs)?;
        child.read_disk_inode(|inode| {
            if !inode.is_dir() {
                return Err(FsError::NotDir);
            }
            for index in 0..inode.size as usize / DIRENT_SZ {
                let entry = child.entry(inode, index)?;
                if !entry.name().is_empty() && entry.name() != ".." {
                    return Err(FsError::NotEmpty);
                }
            }
            Ok(())
        })?;
        self.mutate(&mut fs, |fs| {
            self.modify_disk_inode(|inode| {
                inode.write_at(
                    slot * DIRENT_SZ,
                    DirEntry::empty().as_bytes(),
                    &self.block_device,
                )
            })?;
            child.modify_disk_inode(|inode| {
                inode.clear_with(&self.block_device, |block| fs.dealloc_data(block))
            })?;
            fs.dealloc_inode(id)
        })?;
        self.writeback()?;
        Ok(())
    }
}
