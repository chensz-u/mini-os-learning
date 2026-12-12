use super::{block_cache::mutation_cache, try_get_block_cache, BlockDevice, FsError, BLOCK_SZ};
use alloc::sync::Arc;
/// A bitmap block
type BitmapBlock = [u64; 64];
/// Number of bits in a block
const BLOCK_BITS: usize = BLOCK_SZ * 8;
/// A bitmap
pub struct Bitmap {
    start_block_id: usize,
    blocks: usize,
}

/// Decompose bits into (block_pos, bits64_pos, inner_pos)
fn decomposition(mut bit: usize) -> (usize, usize, usize) {
    let block_pos = bit / BLOCK_BITS;
    bit %= BLOCK_BITS;
    (block_pos, bit / 64, bit % 64)
}

impl Bitmap {
    /// A new bitmap from start block id and number of blocks
    pub fn new(start_block_id: usize, blocks: usize) -> Self {
        Self {
            start_block_id,
            blocks,
        }
    }
    /// Allocate a new block from a block device
    pub fn alloc(&self, block_device: &Arc<dyn BlockDevice>) -> Option<usize> {
        self.alloc_bounded(block_device, self.maximum())
            .expect("format bitmap")
    }
    /// Allocate only inside the actual region described by the superblock.
    pub fn alloc_bounded(
        &self,
        block_device: &Arc<dyn BlockDevice>,
        limit: usize,
    ) -> Result<Option<usize>, FsError> {
        for block_id in 0..self.blocks {
            let pos = mutation_cache(
                block_id + self.start_block_id as usize,
                Arc::clone(block_device),
            )?
            .lock()
            .modify(0, |bitmap_block: &mut BitmapBlock| {
                if let Some((bits64_pos, inner_pos)) =
                    bitmap_block.iter().enumerate().find_map(|(word, bits)| {
                        let base = block_id * BLOCK_BITS + word * 64;
                        let valid = limit.saturating_sub(base).min(64);
                        let mask = if valid == 64 {
                            u64::MAX
                        } else {
                            (1u64 << valid) - 1
                        };
                        let free = !bits & mask;
                        (free != 0).then(|| (word, free.trailing_zeros() as usize))
                    })
                {
                    // modify cache
                    bitmap_block[bits64_pos] |= 1u64 << inner_pos;
                    Some(block_id * BLOCK_BITS + bits64_pos * 64 + inner_pos as usize)
                } else {
                    None
                }
            });
            if pos.is_some() {
                return Ok(pos);
            }
        }
        Ok(None)
    }
    /// Deallocate a block
    pub fn dealloc(&self, block_device: &Arc<dyn BlockDevice>, bit: usize) -> Result<(), FsError> {
        let (block_pos, bits64_pos, inner_pos) = decomposition(bit);
        mutation_cache(block_pos + self.start_block_id, Arc::clone(block_device))?
            .lock()
            .modify(0, |bitmap_block: &mut BitmapBlock| {
                assert!(bitmap_block[bits64_pos] & (1u64 << inner_pos) > 0);
                bitmap_block[bits64_pos] -= 1u64 << inner_pos;
            });
        Ok(())
    }
    /// Get the max number of allocatable blocks
    pub fn maximum(&self) -> usize {
        self.blocks * BLOCK_BITS
    }
    /// Test an allocated identity, rejecting indices outside this bitmap.
    pub fn try_contains(&self, device: &Arc<dyn BlockDevice>, bit: usize) -> Result<bool, FsError> {
        if bit >= self.maximum() {
            return Ok(false);
        }
        let (block, word, offset) = decomposition(bit);
        Ok(
            try_get_block_cache(self.start_block_id + block, device.clone())?
                .lock()
                .read(0, |words: &BitmapBlock| words[word] & (1u64 << offset) != 0),
        )
    }
    /// Count free bits within a true allocation boundary.
    pub fn free_count(
        &self,
        device: &Arc<dyn BlockDevice>,
        limit: usize,
    ) -> Result<usize, FsError> {
        let mut free = 0;
        for block in 0..self.blocks {
            free += try_get_block_cache(self.start_block_id + block, device.clone())?
                .lock()
                .read(0, |words: &BitmapBlock| {
                    words
                        .iter()
                        .enumerate()
                        .map(|(i, word)| {
                            let valid = limit.saturating_sub(block * BLOCK_BITS + i * 64).min(64);
                            let mask = if valid == 64 {
                                u64::MAX
                            } else {
                                (1u64 << valid) - 1
                            };
                            (!word & mask).count_ones() as usize
                        })
                        .sum::<usize>()
                });
        }
        Ok(free)
    }
}
