use crate::FsError;
use core::any::Any;
/// Trait for block devices
/// which reads and writes data in the unit of blocks
pub trait BlockDevice: Send + Sync + Any {
    /// Optional transaction boundary for a write-ahead device.
    fn transactions(&self) -> Option<&dyn crate::journal::Transactions> {
        None
    }

    /// Order and persist earlier writes. A journal must not assume an
    /// unimplemented barrier succeeded.
    fn barrier(&self) -> Result<(), FsError> {
        Err(FsError::Io)
    }
    /// Immutable access mode negotiated when the device is opened.
    fn read_only(&self) -> bool {
        false
    }
    /// Read one block into the buffer.
    fn read_block(&self, block_id: usize, buf: &mut [u8]);
    /// Read a whole sector or report failure. The caller must discard the
    /// entire buffer on error. Existing in-memory devices are infallible.
    fn try_read_block(&self, block_id: usize, buf: &mut [u8]) -> Result<(), FsError> {
        self.read_block(block_id, buf);
        Ok(())
    }
    /// Write one block from the buffer.
    fn write_block(&self, block_id: usize, buf: &[u8]);
    /// A failed transfer must leave the cache dirty for a later sync.
    fn try_write_block(&self, block_id: usize, buf: &[u8]) -> Result<(), FsError> {
        self.write_block(block_id, buf);
        Ok(())
    }
}
