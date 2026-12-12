use super::{
    block_cache_sync_all, get_block_cache, Bitmap, BlockDevice, DiskInode, DiskInodeType, Inode,
    SuperBlock,
};
use crate::{FsError, SpaceInfo, BLOCK_SZ};
use alloc::sync::Arc;
use spin::Mutex;
///An easy file system on block
pub struct EasyFileSystem {
    // Only an error inside a multi-block mutation disables further access.
    pub(crate) aborted: bool,
    ///Real device
    pub block_device: Arc<dyn BlockDevice>,
    ///Inode bitmap
    pub inode_bitmap: Bitmap,
    ///Data bitmap
    pub data_bitmap: Bitmap,
    inode_area_start_block: u32,
    data_area_start_block: u32,
    data_area_blocks: u32,
}

type DataBlock = [u8; BLOCK_SZ];
/// An easy fs over a block device
impl EasyFileSystem {
    /// A data block of block size
    pub fn create(
        block_device: Arc<dyn BlockDevice>,
        total_blocks: u32,
        inode_bitmap_blocks: u32,
    ) -> Arc<Mutex<Self>> {
        // calculate block size of areas & create bitmaps
        let inode_bitmap = Bitmap::new(1, inode_bitmap_blocks as usize);
        let inode_num = inode_bitmap.maximum();
        let inode_area_blocks =
            ((inode_num * core::mem::size_of::<DiskInode>() + BLOCK_SZ - 1) / BLOCK_SZ) as u32;
        let inode_total_blocks = inode_bitmap_blocks + inode_area_blocks;
        let data_total_blocks = total_blocks - 1 - inode_total_blocks;
        let data_bitmap_blocks = (data_total_blocks + 4096) / 4097;
        let data_area_blocks = data_total_blocks - data_bitmap_blocks;
        let data_bitmap = Bitmap::new(
            (1 + inode_total_blocks) as usize,
            data_bitmap_blocks as usize,
        );
        let mut efs = Self {
            aborted: false,
            block_device: Arc::clone(&block_device),
            inode_bitmap,
            data_bitmap,
            inode_area_start_block: 1 + inode_bitmap_blocks,
            data_area_start_block: 1 + inode_total_blocks + data_bitmap_blocks,
            data_area_blocks,
        };
        // clear all blocks
        for i in 0..total_blocks {
            get_block_cache(i as usize, Arc::clone(&block_device))
                .lock()
                .modify(0, |data_block: &mut DataBlock| {
                    for byte in data_block.iter_mut() {
                        *byte = 0;
                    }
                });
        }
        // initialize SuperBlock
        get_block_cache(0, Arc::clone(&block_device)).lock().modify(
            0,
            |super_block: &mut SuperBlock| {
                super_block.initialize(
                    total_blocks,
                    inode_bitmap_blocks,
                    inode_area_blocks,
                    data_bitmap_blocks,
                    data_area_blocks,
                );
            },
        );
        // write back immediately
        // create a inode for root node "/"
        assert_eq!(efs.alloc_inode(), 0);
        let (root_inode_block_id, root_inode_offset) = efs.get_disk_inode_pos(0);
        get_block_cache(root_inode_block_id as usize, Arc::clone(&block_device))
            .lock()
            .modify(root_inode_offset, |disk_inode: &mut DiskInode| {
                disk_inode.initialize(DiskInodeType::Directory);
            });
        block_cache_sync_all();
        Arc::new(Mutex::new(efs))
    }
    /// Open a block device as a filesystem
    pub fn open(block_device: Arc<dyn BlockDevice>) -> Arc<Mutex<Self>> {
        Self::open_checked(block_device, |_| true).expect("Error loading EFS!")
    }
    /// Check the exact sector used to construct the filesystem. Device failures
    /// stay distinct from an unrecognized superblock or incompatible layout.
    pub fn open_checked(
        block_device: Arc<dyn BlockDevice>,
        valid: impl FnOnce(&[u8; BLOCK_SZ]) -> bool,
    ) -> Result<Arc<Mutex<Self>>, FsError> {
        let block = crate::try_get_block_cache(0, block_device.clone())?;
        let cache = block.lock();
        let super_block = cache.get_ref::<SuperBlock>(0);
        if !super_block.is_valid() || !cache.read(0, valid) {
            return Err(FsError::Invalid);
        }
        let inode_total_blocks = super_block.inode_bitmap_blocks + super_block.inode_area_blocks;
        let efs = Self {
            aborted: false,
            block_device,
            inode_bitmap: Bitmap::new(1, super_block.inode_bitmap_blocks as usize),
            data_bitmap: Bitmap::new(
                (1 + inode_total_blocks) as usize,
                super_block.data_bitmap_blocks as usize,
            ),
            inode_area_start_block: 1 + super_block.inode_bitmap_blocks,
            data_area_start_block: 1 + inode_total_blocks + super_block.data_bitmap_blocks,
            data_area_blocks: super_block.data_area_blocks,
        };
        Ok(Arc::new(Mutex::new(efs)))
    }
    /// Get the root inode of the filesystem
    pub fn root_inode(efs: &Arc<Mutex<Self>>) -> Inode {
        let block_device = Arc::clone(&efs.lock().block_device);
        // acquire efs lock temporarily
        let (block_id, block_offset) = efs.lock().get_disk_inode_pos(0);
        // release efs lock
        Inode::new(block_id, block_offset, Arc::clone(efs), block_device)
    }
    /// Get inode by id
    pub fn get_disk_inode_pos(&self, inode_id: u32) -> (u32, usize) {
        let inode_size = core::mem::size_of::<DiskInode>();
        let inodes_per_block = (BLOCK_SZ / inode_size) as u32;
        let block_id = self.inode_area_start_block + inode_id / inodes_per_block;
        (
            block_id,
            (inode_id % inodes_per_block) as usize * inode_size,
        )
    }
    /// Get data block by id
    pub fn get_data_block_id(&self, data_block_id: u32) -> u32 {
        self.data_area_start_block + data_block_id
    }
    /// Allocate a new inode
    pub fn alloc_inode(&mut self) -> u32 {
        self.inode_bitmap.alloc(&self.block_device).unwrap() as u32
    }
    /// Allocate an inode without a resource-exhaustion panic.
    pub fn try_alloc_inode(&mut self) -> Result<u32, FsError> {
        #[cfg(feature = "directory-test")]
        if crate::allocation_failure::fail() {
            return Err(FsError::NoSpace);
        }
        self.inode_bitmap
            .alloc_bounded(&self.block_device, self.inode_bitmap.maximum())?
            .map(|id| id as u32)
            .ok_or(FsError::NoSpace)
    }
    /// Release a non-root inode slot.
    pub fn dealloc_inode(&mut self, id: u32) -> Result<(), FsError> {
        assert!(id != 0);
        self.inode_bitmap.dealloc(&self.block_device, id as usize)
    }
    /// Recover inode identity from its unchanged disk position.
    pub fn inode_id(&self, block: usize, offset: usize) -> u32 {
        ((block - self.inode_area_start_block as usize)
            * (BLOCK_SZ / core::mem::size_of::<DiskInode>())
            + offset / core::mem::size_of::<DiskInode>()) as u32
    }
    /// Read exact bitmap statistics, excluding invalid tail bits.
    pub fn space_info(&self) -> SpaceInfo {
        self.try_space_info().expect("infallible bitmap read")
    }
    /// Return exact counts only if every relevant bitmap block could be read.
    pub fn try_space_info(&self) -> Result<SpaceInfo, FsError> {
        Ok(SpaceInfo {
            data_blocks: self.data_area_blocks as usize,
            free_data_blocks: self
                .data_bitmap
                .free_count(&self.block_device, self.data_area_blocks as usize)?,
            inodes: self.inode_bitmap.maximum(),
            free_inodes: self
                .inode_bitmap
                .free_count(&self.block_device, self.inode_bitmap.maximum())?,
        })
    }

    /// Allocate a data block
    pub fn alloc_data(&mut self) -> u32 {
        self.try_alloc_data().expect("legacy data allocation")
    }
    /// Allocate within the true data area, returning ENOSPC to callers.
    pub fn try_alloc_data(&mut self) -> Result<u32, FsError> {
        #[cfg(feature = "directory-test")]
        if crate::allocation_failure::fail() {
            return Err(FsError::NoSpace);
        }
        self.data_bitmap
            .alloc_bounded(&self.block_device, self.data_area_blocks as usize)?
            .map(|id| id as u32 + self.data_area_start_block)
            .ok_or(FsError::NoSpace)
    }
    /// Deallocate a data block
    pub fn dealloc_data(&mut self, block_id: u32) -> Result<(), FsError> {
        crate::block_cache::mutation_cache(block_id as usize, Arc::clone(&self.block_device))?
            .lock()
            .modify(0, |data_block: &mut DataBlock| {
                data_block.iter_mut().for_each(|p| {
                    *p = 0;
                })
            });
        self.data_bitmap.dealloc(
            &self.block_device,
            (block_id - self.data_area_start_block) as usize,
        )
    }
}
