//! Host-only lock-order regressions. Channels force the contested interval;
//! timeouts bound failures and are not scheduling delays.
extern crate std;

use self::std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use self::std::sync::{mpsc, Mutex as HostMutex};
use self::std::thread;
use self::std::time::Duration;
use super::*;
use alloc::vec;
use alloc::vec::Vec;

static TEST_LOCK: HostMutex<()> = HostMutex::new(());
const DEADLINE: Duration = Duration::from_secs(10);

struct WriteGate {
    entered: mpsc::SyncSender<()>,
    resume: mpsc::Receiver<()>,
}

struct WriteFault {
    disk: Arc<Disk>,
    failing: HostMutex<bool>,
}

impl BlockDevice for WriteFault {
    fn read_block(&self, id: usize, out: &mut [u8]) {
        self.disk.read_block(id, out)
    }
    fn write_block(&self, id: usize, data: &[u8]) {
        self.disk.write_block(id, data)
    }
    fn try_write_block(&self, id: usize, data: &[u8]) -> Result<(), FsError> {
        if *self.failing.lock().unwrap() {
            return Err(FsError::Io);
        }
        self.disk.write_block(id, data);
        Ok(())
    }
}

#[test]
fn failed_eviction_keeps_the_dirty_copy_until_successful_sync() {
    let _serial = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    BLOCK_CACHE_MANAGER.lock().queue.clear();
    let device = Arc::new(WriteFault {
        disk: Disk::new(None),
        failing: HostMutex::new(true),
    });
    get_block_cache(0, device.clone())
        .lock()
        .modify(0, |byte: &mut u8| *byte = 73);
    for id in 1..BLOCK_CACHE_SIZE {
        get_block_cache(id, device.clone());
    }
    let incoming = try_get_block_cache(BLOCK_CACHE_SIZE, device.clone());
    *device.failing.lock().unwrap() = false;
    assert!(matches!(incoming, Err(FsError::Io)));
    assert_eq!(device.disk.writes.lock().unwrap()[0], 0);
    assert_eq!(
        *get_block_cache(0, device.clone()).lock().get_ref::<u8>(0),
        73
    );
    block_cache_sync_all();
    get_block_cache(BLOCK_CACHE_SIZE, device.clone());
    block_cache_sync_all();
    assert_eq!(device.disk.data.lock().unwrap()[0][0], 73);
    assert_eq!(device.disk.writes.lock().unwrap()[0], 1);
}

struct Disk {
    data: HostMutex<Vec<[u8; BLOCK_SZ]>>,
    writes: HostMutex<Vec<usize>>,
    gate: HostMutex<Option<WriteGate>>,
}

impl Disk {
    fn new(gate: Option<WriteGate>) -> Arc<Self> {
        Arc::new(Self {
            data: HostMutex::new(vec![[0; BLOCK_SZ]; BLOCK_CACHE_SIZE + 1]),
            writes: HostMutex::new(vec![0; BLOCK_CACHE_SIZE + 1]),
            gate: HostMutex::new(gate),
        })
    }
}

impl BlockDevice for Disk {
    fn read_block(&self, id: usize, out: &mut [u8]) {
        out.copy_from_slice(&self.data.lock().unwrap()[id]);
    }

    fn write_block(&self, id: usize, data: &[u8]) {
        if id == 0 {
            if let Some(gate) = self.gate.lock().unwrap().take() {
                gate.entered.send(()).unwrap();
                gate.resume
                    .recv_timeout(DEADLINE)
                    .expect("sync was not released");
            }
        }
        self.data.lock().unwrap()[id].copy_from_slice(data);
        self.writes.lock().unwrap()[id] += 1;
    }
}

fn gated_disk() -> (Arc<Disk>, mpsc::Receiver<()>, mpsc::SyncSender<()>) {
    let (entered, entry) = mpsc::sync_channel(1);
    let (resume, release) = mpsc::sync_channel(1);
    (
        Disk::new(Some(WriteGate {
            entered,
            resume: release,
        })),
        entry,
        resume,
    )
}

fn while_sync_is_flushing(
    entered: mpsc::Receiver<()>,
    resume: mpsc::SyncSender<()>,
    check: impl FnOnce(),
) {
    let (finished, done) = mpsc::sync_channel(1);
    let worker = thread::spawn(move || {
        block_cache_sync_all();
        finished.send(()).unwrap();
    });
    entered
        .recv_timeout(DEADLINE)
        .expect("sync did not reach the dirty block");
    // Release the worker even when a regression assertion fails, so RED exits
    // normally instead of leaving a spinning thread behind.
    let result = catch_unwind(AssertUnwindSafe(check));
    resume.send(()).unwrap();
    done.recv_timeout(DEADLINE)
        .expect("sync did not finish after release");
    worker.join().unwrap();
    if let Err(error) = result {
        resume_unwind(error);
    }
}

#[test]
fn sync_all_allows_nested_lookup_while_another_cache_is_locked() {
    let _serial = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    BLOCK_CACHE_MANAGER.lock().queue.clear();
    let (disk, entered, resume) = gated_disk();
    get_block_cache(0, disk.clone())
        .lock()
        .modify(0, |byte: &mut u8| *byte = 11);
    let second = get_block_cache(1, disk.clone());
    let mut held = second.lock();
    held.modify(0, |byte: &mut u8| *byte = 22);
    let device = disk.clone();
    while_sync_is_flushing(entered, resume, move || {
        let mut manager = BLOCK_CACHE_MANAGER
            .try_lock()
            .expect("sync holds the manager while waiting on a cache: nested lookup can deadlock");
        let third = manager.try_get_block_cache(2, device).unwrap();
        drop(manager);
        third.lock().modify(0, |byte: &mut u8| *byte = 33);
        drop(held);
    });
    // A newly inserted block is outside the first sync snapshot.
    block_cache_sync_all();
    let data = disk.data.lock().unwrap();
    assert_eq!([data[0][0], data[1][0], data[2][0]], [11, 22, 33]);
}

#[test]
fn sync_snapshot_does_not_pin_all_slots_and_evicted_dirty_data_is_saved() {
    let _serial = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    BLOCK_CACHE_MANAGER.lock().queue.clear();
    let (disk, entered, resume) = gated_disk();
    for id in 0..BLOCK_CACHE_SIZE {
        get_block_cache(id, disk.clone())
            .lock()
            .modify(0, |byte: &mut u8| *byte = (id + 1) as u8);
    }
    let device = disk.clone();
    while_sync_is_flushing(entered, resume, move || {
        let mut manager = BLOCK_CACHE_MANAGER
            .try_lock()
            .expect("manager held during flush");
        // With sixteen Arc snapshots this panics despite fifteen idle slots.
        let next = manager
            .try_get_block_cache(BLOCK_CACHE_SIZE, device)
            .unwrap();
        assert_eq!(manager.queue.len(), BLOCK_CACHE_SIZE);
        drop(next);
    });
    let data = disk.data.lock().unwrap();
    let writes = disk.writes.lock().unwrap();
    for id in 0..BLOCK_CACHE_SIZE {
        assert_eq!(data[id][0], (id + 1) as u8, "lost dirty block {}", id);
        assert_eq!(writes[id], 1, "wrong write count for block {}", id);
    }
    assert_eq!(writes[BLOCK_CACHE_SIZE], 0);
    for (_, cache) in BLOCK_CACHE_MANAGER.lock().queue.iter() {
        assert_eq!(Arc::strong_count(cache), 1, "sync retained a cache pin");
        assert_eq!(Arc::weak_count(cache), 0, "sync retained snapshot metadata");
    }
}

#[test]
fn sync_preserves_device_identity_and_does_not_rewrite_clean_blocks() {
    let _serial = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    BLOCK_CACHE_MANAGER.lock().queue.clear();
    let first = Disk::new(None);
    let second = Disk::new(None);
    get_block_cache(0, first.clone())
        .lock()
        .modify(0, |byte: &mut u8| *byte = 41);
    get_block_cache(0, second.clone())
        .lock()
        .modify(0, |byte: &mut u8| *byte = 73);
    block_cache_sync_all();
    block_cache_sync_all();
    assert_eq!(first.data.lock().unwrap()[0][0], 41);
    assert_eq!(second.data.lock().unwrap()[0][0], 73);
    assert_eq!(first.writes.lock().unwrap()[0], 1);
    assert_eq!(second.writes.lock().unwrap()[0], 1);
}
