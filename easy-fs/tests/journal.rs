//! Crash cuts across a volatile write cache and a synchronous device.
use easy_fs::{
    journal::{empty_control, inspect, Journal, JournalStatus, Transactions, HOME, VOLUME_BLOCKS},
    BlockDevice, FsError, BLOCK_SZ,
};
use std::convert::TryInto;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

type Sector = [u8; BLOCK_SZ];

#[derive(Clone, Default)]
struct Disk {
    stable: BTreeMap<usize, Sector>,
    volatile: BTreeMap<usize, Sector>,
    through: bool,
    read_only: bool,
    accepted: Vec<Option<usize>>,
    stop: Option<usize>,
}

impl Disk {
    fn fresh(through: bool) -> Self {
        let mut disk = Self {
            through,
            ..Self::default()
        };
        disk.stable.insert(0, empty_control());
        disk
    }

    fn reboot(&self) -> Arc<Medium> {
        Arc::new(Medium(Mutex::new(Self {
            stable: self.stable.clone(),
            through: self.through,
            ..Self::default()
        })))
    }

    fn accept(&mut self, sector: Option<usize>) -> Result<(), FsError> {
        assert!(!self.read_only);
        if self.stop == Some(self.accepted.len()) {
            return Err(FsError::Io);
        }
        self.accepted.push(sector);
        Ok(())
    }
}

struct Medium(Mutex<Disk>);
impl Medium {
    fn sector(&self, id: usize) -> Sector {
        self.0
            .lock()
            .unwrap()
            .stable
            .get(&id)
            .copied()
            .unwrap_or([0; BLOCK_SZ])
    }
}
impl BlockDevice for Medium {
    fn read_only(&self) -> bool {
        self.0.lock().unwrap().read_only
    }
    fn read_block(&self, id: usize, buf: &mut [u8]) {
        assert!(id < VOLUME_BLOCKS);
        let d = self.0.lock().unwrap();
        buf.copy_from_slice(
            d.volatile
                .get(&id)
                .or_else(|| d.stable.get(&id))
                .unwrap_or(&[0; BLOCK_SZ]),
        );
    }
    fn write_block(&self, _: usize, _: &[u8]) {
        panic!("use the fallible write path")
    }
    fn try_write_block(&self, id: usize, buf: &[u8]) -> Result<(), FsError> {
        assert!(id < VOLUME_BLOCKS);
        let mut d = self.0.lock().unwrap();
        d.accept(Some(id))?;
        let target = if d.through {
            &mut d.stable
        } else {
            &mut d.volatile
        };
        target.insert(id, buf.try_into().unwrap());
        Ok(())
    }
    fn barrier(&self) -> Result<(), FsError> {
        let mut d = self.0.lock().unwrap();
        d.accept(None)?;
        let pending = std::mem::take(&mut d.volatile);
        d.stable.extend(pending);
        Ok(())
    }
}

fn write_pair(j: &Journal) {
    j.try_write_block(8, &[1; BLOCK_SZ]).unwrap();
    j.try_write_block(8, &[2; BLOCK_SZ]).unwrap();
    j.try_write_block(11, &[3; BLOCK_SZ]).unwrap();
    let mut read = [0; BLOCK_SZ];
    j.try_read_block(8, &mut read).unwrap();
    assert_eq!(read, [2; BLOCK_SZ]);
}

#[test]
fn every_interrupted_commit_exposes_one_complete_version() {
    for through in [false, true] {
        let full = Disk::fresh(through).reboot();
        let j = Journal::open(full.clone()).unwrap();
        write_pair(&j);
        assert!(full.0.lock().unwrap().accepted.is_empty());
        j.commit().unwrap();
        let requests = full.0.lock().unwrap().accepted.clone();
        assert_eq!(requests.iter().filter(|&&r| r == Some(HOME + 8)).count(), 1);
        assert_eq!(requests.iter().filter(|r| r.is_none()).count(), 4);
        assert_eq!(full.sector(HOME + 11), [3; BLOCK_SZ]);
        for cut in 0..requests.len() {
            let device = Disk::fresh(through).reboot();
            let j = Journal::open(device.clone()).unwrap();
            write_pair(&j);
            device.0.lock().unwrap().stop = Some(cut);
            assert_eq!(j.commit(), Err(FsError::Io));
            assert_eq!(j.try_write_block(10, &[1; BLOCK_SZ]), Err(FsError::Io));
            let reboot = device.0.lock().unwrap().reboot();
            let committed =
                reboot.sector(1) != [0; BLOCK_SZ] || reboot.sector(HOME + 8) == [2; BLOCK_SZ];
            Journal::open(reboot.clone()).unwrap();
            let expected = if committed { (2, 3) } else { (0, 0) };
            assert_eq!(reboot.sector(HOME + 8), [expected.0; BLOCK_SZ], "cut {cut}");
            assert_eq!(
                reboot.sector(HOME + 11),
                [expected.1; BLOCK_SZ],
                "cut {cut}"
            );
            assert_eq!(reboot.sector(1), [0; BLOCK_SZ]);
            let second = reboot.0.lock().unwrap().reboot();
            Journal::open(second.clone()).unwrap();
            assert!(second.0.lock().unwrap().accepted.is_empty());
        }
    }
}

fn pending() -> Arc<Medium> {
    let disk = Disk::fresh(true).reboot();
    let j = Journal::open(disk.clone()).unwrap();
    write_pair(&j);
    // One index, two data sectors and a barrier, then commit marker and barrier.
    disk.0.lock().unwrap().stop = Some(6);
    assert_eq!(j.commit(), Err(FsError::Io));
    assert_ne!(disk.sector(1), [0; BLOCK_SZ]);
    let reboot = disk.0.lock().unwrap().reboot();
    reboot
}

#[test]
fn inspection_distinguishes_redo_from_reclaim_without_writes() {
    let disk = pending();
    let status = || inspect(|id, out| disk.try_read_block(id, out));
    assert_eq!(status(), Ok(JournalStatus::Replay(2)));
    assert!(disk.0.lock().unwrap().accepted.is_empty());
    let j = Journal::open(disk.clone()).unwrap();
    assert_eq!(status(), Ok(JournalStatus::Clean));
    j.set_orphan(42, true).unwrap();
    j.commit().unwrap();
    let writes = disk.0.lock().unwrap().accepted.len();
    assert_eq!(status(), Ok(JournalStatus::Reclaim(1)));
    assert_eq!(disk.0.lock().unwrap().accepted.len(), writes);
    assert_eq!(inspect(|_, _| Err(FsError::Io)), Err(FsError::Io));
}

#[test]
fn replay_is_repeatable_after_each_recovery_failure() {
    for cut in 0..5 {
        let disk = pending();
        disk.0.lock().unwrap().stop = Some(cut);
        assert!(matches!(Journal::open(disk.clone()), Err(FsError::Io)));
        let reboot = disk.0.lock().unwrap().reboot();
        Journal::open(reboot.clone()).unwrap();
        assert_eq!(reboot.sector(HOME + 8), [2; BLOCK_SZ]);
        assert_eq!(reboot.sector(HOME + 11), [3; BLOCK_SZ]);
        assert_eq!(reboot.sector(1), [0; BLOCK_SZ]);
    }
}

#[test]
fn invalid_commit_or_payload_and_readonly_mount_never_write_anything() {
    for sector in [1, 2, 20, 21] {
        let disk = pending();
        disk.0.lock().unwrap().stable.get_mut(&sector).unwrap()[0] ^= 1;
        assert!(matches!(Journal::open(disk.clone()), Err(FsError::Corrupt)));
        assert!(disk.0.lock().unwrap().accepted.is_empty());
    }
    let disk = pending();
    disk.0.lock().unwrap().read_only = true;
    assert!(matches!(
        Journal::open(disk.clone()),
        Err(FsError::ReadOnly)
    ));
    assert!(disk.0.lock().unwrap().accepted.is_empty());
    let clean = Disk::fresh(true).reboot();
    clean.0.lock().unwrap().read_only = true;
    let j = Journal::open(clean.clone()).unwrap();
    assert_eq!(j.try_write_block(8, &[1; BLOCK_SZ]), Err(FsError::ReadOnly));
    j.commit().unwrap();
    assert!(clean.0.lock().unwrap().accepted.is_empty());
}

#[test]
fn full_megabyte_of_distinct_sectors_and_orphan_survive_one_commit() {
    let disk = Disk::fresh(false).reboot();
    let j = Journal::open(disk.clone()).unwrap();
    for id in 1..=2100 {
        j.try_write_block(id, &[(id % 251) as u8; BLOCK_SZ])
            .unwrap();
    }
    j.set_orphan(42, true).unwrap();
    j.commit().unwrap();
    let reboot = disk.0.lock().unwrap().reboot();
    let j = Journal::open(reboot.clone()).unwrap();
    assert!(j.orphans().unwrap().contains(&42));
    for id in 1..=2100 {
        assert_eq!(reboot.sector(HOME + id), [(id % 251) as u8; BLOCK_SZ]);
    }
    j.set_orphan(42, false).unwrap();
    j.commit().unwrap();
    assert_eq!(reboot.sector(0), empty_control());
}
