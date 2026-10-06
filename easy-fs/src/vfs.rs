use super::{
    block_cache_sync_all, get_block_cache, BlockDevice, DirEntry, DiskInode, DiskInodeType,
    EasyFileSystem, FsError, SpaceInfo, BLOCK_SZ, DIRENT_SZ,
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
    /// Call a function over a disk inode to read it
    fn read_disk_inode<V>(&self, f: impl FnOnce(&DiskInode) -> V) -> V {
        get_block_cache(self.block_id, Arc::clone(&self.block_device))
            .lock()
            .read(self.block_offset, f)
    }
    /// Call a function over a disk inode to modify it
    fn modify_disk_inode<V>(&self, f: impl FnOnce(&mut DiskInode) -> V) -> V {
        get_block_cache(self.block_id, Arc::clone(&self.block_device))
            .lock()
            .modify(self.block_offset, f)
    }
    /// Find inode under a disk inode by name
    fn find_inode_id(&self, name: &str, disk_inode: &DiskInode) -> Option<u32> {
        // assert it is a directory
        assert!(disk_inode.is_dir());
        let file_count = (disk_inode.size as usize) / DIRENT_SZ;
        let mut dirent = DirEntry::empty();
        for i in 0..file_count {
            assert_eq!(
                disk_inode.read_at(DIRENT_SZ * i, dirent.as_bytes_mut(), &self.block_device,),
                DIRENT_SZ,
            );
            if !dirent.name().is_empty() && dirent.name() != ".." && dirent.name() == name {
                return Some(dirent.inode_number() as u32);
            }
        }
        None
    }
    /// Find inode under current inode by name
    pub fn find(&self, name: &str) -> Option<Arc<Inode>> {
        let fs = self.fs.lock();
        self.read_disk_inode(|disk_inode| {
            if !disk_inode.is_dir() || name == "." || name == ".." {
                return None;
            }
            self.find_inode_id(name, disk_inode).map(|inode_id| {
                let (block_id, block_offset) = fs.get_disk_inode_pos(inode_id);
                Arc::new(Self::new(
                    block_id,
                    block_offset,
                    self.fs.clone(),
                    self.block_device.clone(),
                ))
            })
        })
    }
    /// Stable identity within this mounted filesystem.
    pub fn inode_id(&self) -> u32 {
        self.fs.lock().inode_id(self.block_id, self.block_offset)
    }
    /// Whether this inode represents a directory.
    pub fn is_dir(&self) -> bool {
        let _fs = self.fs.lock();
        self.read_disk_inode(|inode| inode.is_dir())
    }
    fn inode_locked(&self, id: u32, fs: &EasyFileSystem) -> Result<Arc<Inode>, FsError> {
        if !fs.inode_bitmap.contains(&self.block_device, id as usize) {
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
        let fs = self.fs.lock();
        self.inode_locked(id, &fs)
    }
    /// Read the persisted parent; the legacy root inode is its own parent.
    pub fn parent_id(&self) -> Result<u32, FsError> {
        let fs = self.fs.lock();
        let id = fs.inode_id(self.block_id, self.block_offset);
        let parent = self.read_disk_inode(|inode| {
            if !inode.is_dir() {
                return Err(FsError::NotDir);
            }
            if id == 0 {
                return Ok(0);
            }
            let mut entry = DirEntry::empty();
            if inode.read_at(0, entry.as_bytes_mut(), &self.block_device) != DIRENT_SZ
                || entry.name() != ".."
            {
                return Err(FsError::Corrupt);
            }
            Ok(entry.inode_number())
        })?;
        if parent == id && id != 0 {
            return Err(FsError::Corrupt);
        }
        let inode = self.inode_locked(parent, &fs)?;
        if !inode.read_disk_inode(|inode| inode.is_dir()) {
            return Err(FsError::Corrupt);
        }
        Ok(parent)
    }
    /// Exact physical allocation statistics.
    pub fn space_info(&self) -> SpaceInfo {
        self.fs.lock().space_info()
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
        fs: &mut MutexGuard<EasyFileSystem>,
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
                Err(error) => {
                    for block in blocks {
                        fs.dealloc_data(block);
                    }
                    return Err(error);
                }
            }
        }
        inode.increase_size(new_size, blocks, &self.block_device);
        Ok(())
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
        let mut fs = self.fs.lock();
        let slot = self.read_disk_inode(|inode| {
            if !inode.is_dir() {
                return Err(FsError::NotDir);
            }
            if self.find_inode_id(name, inode).is_some() {
                return Err(FsError::Exists);
            }
            let count = inode.size as usize / DIRENT_SZ;
            let mut entry = DirEntry::empty();
            for i in 0..count {
                inode.read_at(i * DIRENT_SZ, entry.as_bytes_mut(), &self.block_device);
                if entry.name().is_empty() {
                    return Ok(i);
                }
            }
            Ok(count)
        })?;
        let id = fs.try_alloc_inode()?;
        let child = self.inode_locked(id, &fs)?;
        child.modify_disk_inode(|inode| inode.initialize(kind));
        // Never lock child and parent inode caches simultaneously: their inode
        // records commonly share the same physical cache block.
        let parent_id = fs.inode_id(self.block_id, self.block_offset);
        let prepared = child.modify_disk_inode(|inode| {
            if inode.is_dir() {
                self.increase_size(DIRENT_SZ as u32, inode, &mut fs)?;
                inode.write_at(
                    0,
                    DirEntry::new("..", parent_id).as_bytes(),
                    &self.block_device,
                );
            }
            Ok(())
        });
        if let Err(error) = prepared {
            fs.dealloc_inode(id);
            return Err(error);
        }
        let result = self.modify_disk_inode(|root| {
            self.increase_size(((slot + 1) * DIRENT_SZ) as u32, root, &mut fs)
        });
        if let Err(error) = result {
            child.modify_disk_inode(|inode| {
                inode.clear_with(&self.block_device, |block| fs.dealloc_data(block))
            });
            fs.dealloc_inode(id);
            return Err(error);
        }
        self.modify_disk_inode(|root| {
            root.write_at(
                slot * DIRENT_SZ,
                DirEntry::new(name, id).as_bytes(),
                &self.block_device,
            );
        });
        block_cache_sync_all();
        Ok(child)
    }
    /// Source-compatible fallible file creation wrapper.
    pub fn create(&self, name: &str) -> Option<Arc<Inode>> {
        self.create_checked(name).ok()
    }
    /// Remove a name while retaining its inode and every data block.
    pub fn detach(&self, name: &str) -> Result<Arc<Inode>, FsError> {
        if !Self::valid_name(name) {
            return Err(FsError::Invalid);
        }
        let fs = self.fs.lock();
        let id = self.read_disk_inode(|root| {
            if !root.is_dir() {
                return Err(FsError::NotDir);
            }
            self.find_inode_id(name, root).ok_or(FsError::NotFound)
        })?;
        let child = self.inode_locked(id, &fs)?;
        if child.read_disk_inode(|inode| inode.is_dir()) {
            return Err(FsError::IsDir);
        }
        let id = self.modify_disk_inode(|root| {
            if !root.is_dir() {
                return Err(FsError::NotDir);
            }
            let mut entry = DirEntry::empty();
            for slot in 0..root.size as usize / DIRENT_SZ {
                root.read_at(slot * DIRENT_SZ, entry.as_bytes_mut(), &self.block_device);
                if !entry.name().is_empty() && entry.name() == name {
                    let id = entry.inode_number();
                    root.write_at(
                        slot * DIRENT_SZ,
                        DirEntry::empty().as_bytes(),
                        &self.block_device,
                    );
                    return Ok(id);
                }
            }
            Err(FsError::NotFound)
        })?;
        let (block, offset) = fs.get_disk_inode_pos(id);
        block_cache_sync_all();
        Ok(Arc::new(Self::new(
            block,
            offset,
            self.fs.clone(),
            self.block_device.clone(),
        )))
    }
    /// List inodes under current inode
    pub fn ls(&self) -> Vec<String> {
        let _fs = self.fs.lock();
        self.read_disk_inode(|disk_inode| {
            if !disk_inode.is_dir() {
                return Vec::new();
            }
            let file_count = (disk_inode.size as usize) / DIRENT_SZ;
            let mut v: Vec<String> = Vec::new();
            for i in 0..file_count {
                let mut dirent = DirEntry::empty();
                assert_eq!(
                    disk_inode.read_at(i * DIRENT_SZ, dirent.as_bytes_mut(), &self.block_device,),
                    DIRENT_SZ,
                );
                if !dirent.name().is_empty() && dirent.name() != ".." {
                    v.push(String::from(dirent.name()));
                }
            }
            v
        })
    }
    /// Return the logical file size for bounded allocation checks.
    pub fn size(&self) -> usize {
        let _fs = self.fs.lock();
        self.read_disk_inode(|disk_inode| disk_inode.size as usize)
    }
    /// Read data from current inode
    pub fn read_at(&self, offset: usize, buf: &mut [u8]) -> usize {
        let _fs = self.fs.lock();
        self.read_disk_inode(|disk_inode| disk_inode.read_at(offset, buf, &self.block_device))
    }
    /// Write atomically with respect to allocation failures.
    pub fn try_write_at(&self, offset: usize, buf: &[u8]) -> Result<usize, FsError> {
        if buf.is_empty() {
            return Ok(0);
        }
        let end = offset
            .checked_add(buf.len())
            .filter(|n| *n <= (28 + 128 + 128 * 128) * BLOCK_SZ)
            .ok_or(FsError::Invalid)?;
        let mut fs = self.fs.lock();
        let written = self.modify_disk_inode(|inode| {
            if !inode.is_file() {
                return Err(FsError::IsDir);
            }
            self.increase_size(end as u32, inode, &mut fs)?;
            Ok(inode.write_at(offset, buf, &self.block_device))
        })?;
        block_cache_sync_all();
        Ok(written)
    }
    /// Source-compatible write wrapper; failure writes no bytes.
    pub fn write_at(&self, offset: usize, buf: &[u8]) -> usize {
        self.try_write_at(offset, buf).unwrap_or(0)
    }
    fn clear_locked(&self, fs: &mut MutexGuard<EasyFileSystem>) -> Result<(), FsError> {
        self.modify_disk_inode(|inode| {
            if !inode.is_file() {
                return Err(FsError::IsDir);
            }
            inode.clear_with(&self.block_device, |block| fs.dealloc_data(block));
            Ok(())
        })
    }
    /// Truncate a file using no temporary block vector.
    pub fn try_clear(&self) -> Result<(), FsError> {
        let mut fs = self.fs.lock();
        self.clear_locked(&mut fs)?;
        block_cache_sync_all();
        Ok(())
    }
    /// Source-compatible truncation wrapper.
    pub fn clear(&self) {
        let _ = self.try_clear();
    }
    /// Release an already detached file. Caller must ensure all handles are gone.
    pub fn reclaim(&self) -> Result<(), FsError> {
        let mut fs = self.fs.lock();
        let id = fs.inode_id(self.block_id, self.block_offset);
        if id == 0 {
            return Err(FsError::Invalid);
        }
        self.clear_locked(&mut fs)?;
        fs.dealloc_inode(id);
        block_cache_sync_all();
        Ok(())
    }
    /// Remove and reclaim an empty directory. Caller must exclude live cwd users.
    pub fn remove_dir_checked(&self, name: &str) -> Result<(), FsError> {
        if !Self::valid_name(name) {
            return Err(FsError::Invalid);
        }
        let mut fs = self.fs.lock();
        let (id, slot) = self.read_disk_inode(|inode| {
            if !inode.is_dir() {
                return Err(FsError::NotDir);
            }
            let mut entry = DirEntry::empty();
            for slot in 0..inode.size as usize / DIRENT_SZ {
                inode.read_at(slot * DIRENT_SZ, entry.as_bytes_mut(), &self.block_device);
                if entry.name() == name {
                    return Ok((entry.inode_number(), slot));
                }
            }
            Err(FsError::NotFound)
        })?;
        if id == 0 {
            return Err(FsError::Invalid);
        }
        let child = self.inode_locked(id, &fs)?;
        child.read_disk_inode(|inode| {
            if !inode.is_dir() {
                return Err(FsError::NotDir);
            }
            let mut entry = DirEntry::empty();
            for index in 0..inode.size as usize / DIRENT_SZ {
                inode.read_at(index * DIRENT_SZ, entry.as_bytes_mut(), &self.block_device);
                if !entry.name().is_empty() && entry.name() != ".." {
                    return Err(FsError::NotEmpty);
                }
            }
            Ok(())
        })?;
        // All fallible checks precede the commit; child clearing visits both index levels.
        self.modify_disk_inode(|inode| {
            inode.write_at(
                slot * DIRENT_SZ,
                DirEntry::empty().as_bytes(),
                &self.block_device,
            );
        });
        child.modify_disk_inode(|inode| {
            inode.clear_with(&self.block_device, |block| fs.dealloc_data(block))
        });
        fs.dealloc_inode(id);
        block_cache_sync_all();
        Ok(())
    }
}
