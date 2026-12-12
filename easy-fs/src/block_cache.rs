use super::{BlockDevice, FsError, BLOCK_SZ};
use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::sync::{Arc, Weak};
use core::alloc::Layout;
use core::mem::ManuallyDrop;
use core::ptr::{addr_of, addr_of_mut};
use core::slice;
use lazy_static::*;
use spin::Mutex;

/// Use `ManuallyDrop` to ensure data is deallocated with an alignment of `BLOCK_SZ`
struct CacheData(ManuallyDrop<Box<[u8; BLOCK_SZ]>>);

impl CacheData {
    fn try_new() -> Result<Self, FsError> {
        let data = unsafe {
            let raw = alloc::alloc::alloc_zeroed(Self::layout());
            if raw.is_null() {
                return Err(FsError::NoMemory);
            }
            Box::from_raw(raw as *mut [u8; BLOCK_SZ])
        };
        Ok(Self(ManuallyDrop::new(data)))
    }

    fn layout() -> Layout {
        Layout::from_size_align(BLOCK_SZ, BLOCK_SZ).unwrap()
    }
}

impl Drop for CacheData {
    fn drop(&mut self) {
        let ptr = self.0.as_mut_ptr();
        unsafe { alloc::alloc::dealloc(ptr, Self::layout()) };
    }
}

impl AsRef<[u8]> for CacheData {
    fn as_ref(&self) -> &[u8] {
        let ptr = self.0.as_ptr() as *const u8;
        unsafe { slice::from_raw_parts(ptr, BLOCK_SZ) }
    }
}

impl AsMut<[u8]> for CacheData {
    fn as_mut(&mut self) -> &mut [u8] {
        let ptr = self.0.as_mut_ptr() as *mut u8;
        unsafe { slice::from_raw_parts_mut(ptr, BLOCK_SZ) }
    }
}

/// Cached block inside memory
pub struct BlockCache {
    /// cached block data
    cache: CacheData,
    /// underlying block id
    block_id: usize,
    /// underlying block device
    block_device: Arc<dyn BlockDevice>,
    /// whether the block is dirty
    modified: bool,
}

impl BlockCache {
    /// Load a new BlockCache from disk.
    fn try_new(block_id: usize, block_device: Arc<dyn BlockDevice>) -> Result<Self, FsError> {
        let mut cache = CacheData::try_new()?;
        block_device.try_read_block(block_id, cache.as_mut())?;
        Ok(Self {
            cache,
            block_id,
            block_device,
            modified: false,
        })
    }
    /// Get the address of an offset inside the cached block data
    fn addr_of_offset(&self, offset: usize) -> *const u8 {
        addr_of!(self.cache.as_ref()[offset])
    }

    fn addr_of_offset_mut(&mut self, offset: usize) -> *mut u8 {
        addr_of_mut!(self.cache.as_mut()[offset])
    }

    pub fn get_ref<T>(&self, offset: usize) -> &T
    where
        T: Sized,
    {
        let type_size = core::mem::size_of::<T>();
        assert!(offset + type_size <= BLOCK_SZ);
        let addr = self.addr_of_offset(offset) as *const T;
        unsafe { &*addr }
    }

    pub fn get_mut<T>(&mut self, offset: usize) -> &mut T
    where
        T: Sized,
    {
        let type_size = core::mem::size_of::<T>();
        assert!(offset + type_size <= BLOCK_SZ);
        self.modified = true;
        let addr = self.addr_of_offset_mut(offset) as *mut T;
        unsafe { &mut *addr }
    }

    pub fn read<T, V>(&self, offset: usize, f: impl FnOnce(&T) -> V) -> V {
        f(self.get_ref(offset))
    }

    pub fn modify<T, V>(&mut self, offset: usize, f: impl FnOnce(&mut T) -> V) -> V {
        f(self.get_mut(offset))
    }

    fn try_sync(&mut self) -> Result<(), FsError> {
        if self.modified {
            self.block_device
                .try_write_block(self.block_id, self.cache.as_ref())?;
            self.modified = false;
        }
        Ok(())
    }
}
/// Use a block cache of 16 blocks
const BLOCK_CACHE_SIZE: usize = 16;

pub struct BlockCacheManager {
    queue: VecDeque<((usize, usize), Arc<Mutex<BlockCache>>)>,
}

impl BlockCacheManager {
    pub fn new() -> Self {
        Self {
            queue: VecDeque::new(),
        }
    }

    fn try_get_block_cache(
        &mut self,
        block_id: usize,
        block_device: Arc<dyn BlockDevice>,
    ) -> Result<Arc<Mutex<BlockCache>>, FsError> {
        let key = (block_id, Arc::as_ptr(&block_device) as *const () as usize);
        if let Some(pair) = self.queue.iter().find(|pair| pair.0 == key) {
            Ok(Arc::clone(&pair.1))
        } else {
            // substitute
            if self.queue.len() == BLOCK_CACHE_SIZE {
                // from front to tail
                if let Some((idx, _)) = self
                    .queue
                    .iter()
                    .enumerate()
                    .find(|(_, pair)| Arc::strong_count(&pair.1) == 1)
                {
                    // Only the manager holds this entry, so no client can be
                    // waiting for the manager with this cache locked. Evict
                    // only after writeback succeeds, never from Drop.
                    self.queue[idx].1.lock().try_sync()?;
                    self.queue.remove(idx);
                } else {
                    return Err(FsError::NoMemory);
                }
            }
            // Publish only a complete read. A device may have partially filled
            // the transfer buffer before reporting an error.
            let block_cache = Arc::new(Mutex::new(BlockCache::try_new(block_id, block_device)?));
            self.queue.push_back((key, Arc::clone(&block_cache)));
            Ok(block_cache)
        }
    }
}

lazy_static! {
    /// The global block cache manager
    pub static ref BLOCK_CACHE_MANAGER: Mutex<BlockCacheManager> =
        Mutex::new(BlockCacheManager::new());
}
/// Get the block cache corresponding to the given block id and block device
pub fn get_block_cache(
    block_id: usize,
    block_device: Arc<dyn BlockDevice>,
) -> Arc<Mutex<BlockCache>> {
    try_get_block_cache(block_id, block_device).expect("infallible block cache access")
}

pub(crate) fn try_get_block_cache(
    block_id: usize,
    block_device: Arc<dyn BlockDevice>,
) -> Result<Arc<Mutex<BlockCache>>, FsError> {
    BLOCK_CACHE_MANAGER
        .lock()
        .try_get_block_cache(block_id, block_device)
}
/// A failed multi-block mutation may leave inconsistent private changes.
/// The caller holds the filesystem lock and has disabled this mount.
pub(crate) fn discard_device(device: &Arc<dyn BlockDevice>) {
    let id = Arc::as_ptr(device) as *const () as usize;
    BLOCK_CACHE_MANAGER
        .lock()
        .queue
        .retain(|((_, dev), _)| *dev != id);
}

/// Cache misses inside a metadata commit cannot be retried independently.
/// Report any failed acquisition to the mount's mutation boundary.
pub(crate) fn mutation_cache(
    block: usize,
    device: Arc<dyn BlockDevice>,
) -> Result<Arc<Mutex<BlockCache>>, FsError> {
    try_get_block_cache(block, device).map_err(|_| FsError::Io)
}

/// Sync the current cache snapshot; concurrent later writes need another sync.
pub fn block_cache_sync_all() {
    try_block_cache_sync_all().expect("infallible filesystem writeback")
}

/// Flush dirty entries until the first device failure. Failed entries stay
/// dirty and can be flushed again without re-executing the filesystem call.
pub fn try_block_cache_sync_all() -> Result<(), FsError> {
    // Weak entries leave idle slots evictable, without allocating a snapshot.
    let mut snapshot: [Option<Weak<Mutex<BlockCache>>>; BLOCK_CACHE_SIZE] =
        core::array::from_fn(|_| None);
    {
        let manager = BLOCK_CACHE_MANAGER.lock();
        for (entry, (_, cache)) in snapshot.iter_mut().zip(manager.queue.iter()) {
            *entry = Some(Arc::downgrade(cache));
        }
    }
    for entry in IntoIterator::into_iter(snapshot).flatten() {
        let cache = {
            // Serialize upgrade with eviction's strong_count == 1 check. An
            // upgrade outside this lock could keep an evicted cache alive and
            // let a later lookup create a second copy of the same dirty block.
            let _manager = BLOCK_CACHE_MANAGER.lock();
            entry.upgrade()
        };
        if let Some(cache) = cache {
            // Inode operations can request the manager while holding a cache.
            // Never hold the manager while waiting on this lock or doing I/O.
            cache.lock().try_sync()?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "block_cache_tests.rs"]
mod tests;
