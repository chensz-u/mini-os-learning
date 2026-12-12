//! A redo journal for a single 32 MiB MiniOS volume with a separate 2 MiB prefix.
//! The cache may evict during a mutation. Such writes stay in the staging area
//! until the filesystem has completed the mutation and drained its dirty cache.
mod format;
use crate::{BlockDevice, FsError, BLOCK_SZ};
use alloc::{sync::Arc, vec::Vec};
use core::convert::TryInto;
use spin::Mutex;

/// Number of physical sectors preceding the unmodified easy-fs image.
pub const HOME: usize = 4096;
/// Exact physical sector count, including the journal.
pub const VOLUME_BLOCKS: usize = HOME + 65536;
/// All 128 file objects plus one temporary detach during an immediate unlink.
pub const ORPHANS: usize = 129;
const INDEX: usize = 2;
const PAYLOAD: usize = 20;
const PER_SECTOR: usize = BLOCK_SZ / 4;
const MAX_RECORDS: usize = (PAYLOAD - INDEX) * PER_SECTOR;
const _: () = assert!(PAYLOAD + MAX_RECORDS <= HOME);
type Sector = [u8; BLOCK_SZ];
const CLEAN: Sector = [0; BLOCK_SZ];

/// Canonical volume descriptor for a newly created journal image.
pub fn empty_control() -> Sector {
    format::control(&[0; ORPHANS])
}

/// Metadata shared by the file lifecycle and the journal. Plain disks do not
/// implement this extension and keep their original on-disk format.
pub trait Transactions: Send + Sync {
    /// Commit a completed filesystem update. Cache eviction alone never commits.
    fn commit(&self) -> Result<(), FsError>;
    /// A failed commit needs a fresh mount before any further filesystem use.
    fn failed(&self) -> bool;
    /// Include an unlink or final reclamation in this update.
    fn set_orphan(&self, id: u32, detached: bool) -> Result<(), FsError>;
    /// Detached inode numbers that lost their last live reference on reboot.
    fn orphans(&self) -> Result<[u16; ORPHANS], FsError>;
}

struct Entry {
    destination: u32,
    bytes: Sector,
}
struct State {
    staged: Vec<Entry>,
    failed: bool,
}

impl State {
    fn read(&self, raw: &dyn BlockDevice, target: usize, out: &mut [u8]) -> Result<(), FsError> {
        if self.failed {
            return Err(FsError::Io);
        }
        if let Some(record) = self
            .staged
            .iter()
            .find(|r| r.destination as usize == target)
        {
            out.copy_from_slice(&record.bytes);
            Ok(())
        } else {
            raw.try_read_block(target, out)
        }
    }

    fn stage(&mut self, target: usize, bytes: &[u8]) -> Result<(), FsError> {
        if self.failed {
            return Err(FsError::Io);
        }
        if let Some(entry) = self
            .staged
            .iter_mut()
            .find(|r| r.destination as usize == target)
        {
            entry.bytes.copy_from_slice(bytes);
        } else {
            // Reserved at mount. Overflow during mutation must not publish a prefix.
            if self.staged.len() == MAX_RECORDS {
                self.failed = true;
                return Err(FsError::Io);
            }
            self.staged.push(Entry {
                destination: target as u32,
                bytes: bytes.try_into().unwrap(),
            });
        }
        Ok(())
    }
}

/// A diagnostic for the journal prefix only. A valid redo record still
/// requires replay before anyone can check or use the filesystem tree.
#[derive(Debug, Eq, PartialEq)]
pub enum JournalStatus {
    /// No committed sectors and no detached files.
    Clean,
    /// Number of verified sectors to install before inspecting the tree.
    Replay(usize),
    /// Number of detached inode candidates to check on a writable mount.
    Reclaim(usize),
}

/// Offline inspection accepts only a reader. It uses the mount decoder but
/// cannot install a commit, clear the marker or reclaim an inode.
pub fn inspect(
    read: impl FnMut(usize, &mut [u8]) -> Result<(), FsError>,
) -> Result<JournalStatus, FsError> {
    Journal::load(read, false, &mut Vec::new())
}

/// Journaled block device. Addresses above this layer are always logical.
/// Sector writes must be atomic and the backing device must honor barriers.
pub struct Journal {
    raw: Arc<dyn BlockDevice>,
    state: Mutex<State>,
    replayed: usize,
}

impl Journal {
    /// Validate the volume and replay a complete commit before opening easy-fs.
    /// The caller checks physical geometry. Opening never formats a device.
    pub fn open(raw: Arc<dyn BlockDevice>) -> Result<Self, FsError> {
        let read_only = raw.read_only();
        let mut staged = Vec::new();
        // A read-only mount rejects pending commits and never stages writes.
        // Writable mounts reserve before the first filesystem mutation.
        if !read_only {
            staged
                .try_reserve_exact(MAX_RECORDS)
                .map_err(|_| FsError::NoMemory)?;
        }
        Self::load(
            |id, out| raw.try_read_block(id, out),
            read_only,
            &mut staged,
        )?;
        let replayed = staged.len();
        if replayed != 0 {
            Self::install(&*raw, &staged)?;
            staged.clear();
        }
        Ok(Self {
            raw,
            state: Mutex::new(State {
                staged,
                failed: false,
            }),
            replayed,
        })
    }

    /// Number of sectors installed by this mount, zero for clean opens.
    pub fn replayed(&self) -> usize {
        self.replayed
    }

    fn load(
        mut read: impl FnMut(usize, &mut [u8]) -> Result<(), FsError>,
        reject_pending: bool,
        staged: &mut Vec<Entry>,
    ) -> Result<JournalStatus, FsError> {
        let mut header = CLEAN;
        read(0, &mut header)?;
        let ids = format::decode_control(&header)?;
        read(1, &mut header)?;
        if header == CLEAN {
            let orphans = ids.iter().filter(|&&id| id != 0).count();
            return Ok(if orphans == 0 {
                JournalStatus::Clean
            } else {
                JournalStatus::Reclaim(orphans)
            });
        }
        let count = format::record_count(&header)?;
        if reject_pending {
            return Err(FsError::ReadOnly);
        }
        // On a writable mount the buffer already holds MAX_RECORDS capacity.
        staged
            .try_reserve_exact(count)
            .map_err(|_| FsError::NoMemory)?;
        let mut index = CLEAN;
        for i in 0..count {
            if i % PER_SECTOR == 0 {
                read(INDEX + i / PER_SECTOR, &mut index)?;
            }
            let pos = i % PER_SECTOR * 4;
            let destination = u32::from_le_bytes(index[pos..pos + 4].try_into().unwrap());
            let target = destination as usize;
            // Only the orphan descriptor and mutable easy-fs sectors are legal.
            if (target != 0 && !(HOME + 1..VOLUME_BLOCKS).contains(&target))
                || staged.iter().any(|r| r.destination == destination)
            {
                return Err(FsError::Corrupt);
            }
            let mut bytes = CLEAN;
            read(PAYLOAD + i, &mut bytes)?;
            if target == 0 {
                format::decode_control(&bytes)?;
            }
            staged.push(Entry { destination, bytes });
        }
        if format::marker(staged) != header {
            return Err(FsError::Corrupt);
        }
        Ok(JournalStatus::Replay(count))
    }

    fn persist(&self, entries: &[Entry]) -> Result<(), FsError> {
        for (page, group) in entries.chunks(PER_SECTOR).enumerate() {
            let mut index = CLEAN;
            for (slot, entry) in index.chunks_exact_mut(4).zip(group) {
                slot.copy_from_slice(&entry.destination.to_le_bytes());
            }
            self.raw.try_write_block(INDEX + page, &index)?;
        }
        for (i, entry) in entries.iter().enumerate() {
            self.raw.try_write_block(PAYLOAD + i, &entry.bytes)?;
        }
        self.raw.barrier()?;
        self.raw.try_write_block(1, &format::marker(entries))?;
        self.raw.barrier()?;
        Self::install(&*self.raw, entries)
    }

    fn install(raw: &dyn BlockDevice, entries: &[Entry]) -> Result<(), FsError> {
        for entry in entries {
            raw.try_write_block(entry.destination as usize, &entry.bytes)?;
        }
        raw.barrier()?;
        raw.try_write_block(1, &CLEAN)?;
        raw.barrier()
    }
}

impl Transactions for Journal {
    fn commit(&self) -> Result<(), FsError> {
        let mut state = self.state.lock();
        if state.failed {
            return Err(FsError::Io);
        }
        if state.staged.is_empty() {
            return Ok(());
        }
        if let Err(e) = self.persist(&state.staged) {
            // Never reuse a log whose commit marker may be on the medium.
            state.failed = true;
            return Err(e);
        }
        state.staged.clear();
        Ok(())
    }

    fn failed(&self) -> bool {
        self.state.lock().failed
    }

    fn set_orphan(&self, id: u32, detached: bool) -> Result<(), FsError> {
        if self.read_only() {
            return Err(FsError::ReadOnly);
        }
        if !(1..4096).contains(&id) {
            return Err(FsError::Corrupt);
        }
        let id = id as u16;
        let mut state = self.state.lock();
        let mut bytes = CLEAN;
        state.read(&*self.raw, 0, &mut bytes)?;
        let mut ids = format::decode_control(&bytes)?;
        if detached {
            if ids.contains(&id) {
                return Err(FsError::Corrupt);
            }
            *ids.iter_mut().find(|i| **i == 0).ok_or(FsError::NoSpace)? = id;
        } else {
            let slot = ids.iter_mut().find(|i| **i == id).ok_or(FsError::Corrupt)?;
            *slot = 0;
        }
        state.stage(0, &format::control(&ids))
    }

    fn orphans(&self) -> Result<[u16; ORPHANS], FsError> {
        let mut bytes = CLEAN;
        self.state.lock().read(&*self.raw, 0, &mut bytes)?;
        format::decode_control(&bytes)
    }
}

impl BlockDevice for Journal {
    fn transactions(&self) -> Option<&dyn Transactions> {
        Some(self)
    }
    fn read_only(&self) -> bool {
        self.raw.read_only()
    }
    fn read_block(&self, id: usize, out: &mut [u8]) {
        self.try_read_block(id, out).expect("journal read");
    }
    fn write_block(&self, id: usize, data: &[u8]) {
        self.try_write_block(id, data).expect("journal stage");
    }
    fn try_read_block(&self, id: usize, out: &mut [u8]) -> Result<(), FsError> {
        if id >= VOLUME_BLOCKS - HOME || out.len() != BLOCK_SZ {
            return Err(FsError::Invalid);
        }
        self.state.lock().read(&*self.raw, HOME + id, out)
    }
    fn try_write_block(&self, id: usize, data: &[u8]) -> Result<(), FsError> {
        if id == 0 || id >= VOLUME_BLOCKS - HOME || data.len() != BLOCK_SZ {
            return Err(FsError::Invalid);
        }
        if self.read_only() {
            return Err(FsError::ReadOnly);
        }
        self.state.lock().stage(HOME + id, data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct ReadOnlyVolume;
    impl BlockDevice for ReadOnlyVolume {
        fn read_only(&self) -> bool {
            true
        }
        fn read_block(&self, id: usize, out: &mut [u8]) {
            match id {
                0 => out.copy_from_slice(&empty_control()),
                1 => out.fill(0),
                _ => panic!("unexpected data read during mount"),
            }
        }
        fn write_block(&self, _: usize, _: &[u8]) {
            panic!("write on a read-only volume")
        }
    }

    #[test]
    fn read_only_mount_needs_no_transaction_storage() {
        let journal = Journal::open(Arc::new(ReadOnlyVolume)).unwrap();
        assert_eq!(journal.set_orphan(7, true), Err(FsError::ReadOnly));
        assert_eq!(journal.try_write_block(1, &CLEAN), Err(FsError::ReadOnly));
        journal.commit().unwrap();
        assert_eq!(journal.state.lock().staged.capacity(), 0);
    }
}
