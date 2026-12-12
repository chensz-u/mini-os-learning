use super::*;
use alloc::vec;
use easy_fs::BLOCK_SZ;
static TEST_LOCK: Mutex<()> = Mutex::new(());

struct MemoryDisk(Mutex<alloc::vec::Vec<u8>>);
impl BlockDevice for MemoryDisk {
    fn barrier(&self) -> Result<(), FsError> {
        Ok(())
    }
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
    let disk: Arc<dyn BlockDevice> = Arc::new(MemoryDisk(Mutex::new(vec![0; BLOCKS * BLOCK_SZ])));
    let fs = EasyFileSystem::create(disk.clone(), BLOCKS as u32, 1);
    EasyFileSystem::root_inode(&fs)
        .create_checked("visible")
        .unwrap();
    try_sync().unwrap();
    assert!(try_mount(disk.clone()).is_ok());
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
        assert!(try_mount(fault).is_ok());
        assert!(open("visible", 0).is_ok());
    }
}

#[test]
fn failed_sector_never_reaches_copyout_or_advances_the_cursor() {
    let _serial = TEST_LOCK.lock();
    let disk: Arc<dyn BlockDevice> = Arc::new(MemoryDisk(Mutex::new(vec![0; BLOCKS * BLOCK_SZ])));
    let fs = EasyFileSystem::create(disk.clone(), BLOCKS as u32, 1);
    let inode = EasyFileSystem::root_inode(&fs)
        .create_checked("data")
        .unwrap();
    let mut data = vec![0; 158 * BLOCK_SZ];
    for (i, block) in data.chunks_mut(BLOCK_SZ).enumerate() {
        block.fill(i as u8);
    }
    inode.try_write_at(0, &data).unwrap();
    try_sync().unwrap();
    // New device identities give each attempt a cold data/index cache.
    // Exercise each level plus failure after copying the first sector.
    for (first, levels) in [(0, 0), (28, 1), (156, 2)] {
        for after in 0..=levels + 1 {
            let fault = Arc::new(ReadFault {
                disk: disk.clone(),
                after: Mutex::new(None),
            });
            assert!(try_mount(fault.clone()).is_ok());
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

#[test]
fn mapped_sector_error_keeps_pin_and_allows_a_clean_reread() {
    let _serial = TEST_LOCK.lock();
    let disk: Arc<dyn BlockDevice> = Arc::new(MemoryDisk(Mutex::new(vec![0; BLOCKS * BLOCK_SZ])));
    let fs = EasyFileSystem::create(disk.clone(), BLOCKS as u32, 1);
    let file = EasyFileSystem::root_inode(&fs)
        .create_checked("pages")
        .unwrap();
    let data = [0x4a; 4096];
    file.try_write_at(0, &data).unwrap();
    try_sync().unwrap();
    let fault = Arc::new(ReadFault {
        disk,
        after: Mutex::new(None),
    });
    try_mount(fault.clone()).unwrap();
    let pin = open("pages", 0).unwrap().mapping().unwrap();
    let mut scratch = [0; 4096];
    *fault.after.lock() = Some(1);
    assert_eq!(pin.read_at(0, &mut scratch), Err(mini_abi::EIO));
    assert_eq!(*fault.after.lock(), None);
    assert_eq!(pin.read_at(0, &mut scratch), Ok(4096));
    assert_eq!(scratch, data);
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
    let disk: Arc<dyn BlockDevice> = Arc::new(MemoryDisk(Mutex::new(vec![0; BLOCKS * BLOCK_SZ])));
    EasyFileSystem::create(disk.clone(), BLOCKS as u32, 1);
    let fault = Arc::new(WriteFault {
        disk: disk.clone(),
        failed: AtomicBool::new(false),
    });
    assert!(try_mount(fault.clone()).is_ok());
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
    assert!(try_mount(Arc::new(ReadOnlyDisk(disk.clone()))).is_ok());
    let mut data = [0; 4];
    assert_eq!(open("data", 0).unwrap().read(&mut data), Ok(4));
    assert_eq!(data, *b"abcd");

    assert!(try_mount(fault.clone()).is_ok());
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
    assert!(try_mount(disk).is_ok());
    assert!(matches!(open("data", 0), Err(mini_abi::ENOENT)));
    assert_eq!(statfs(0).unwrap(), baseline);
}

#[test]
fn interrupted_clear_aborts_only_the_affected_mount() {
    let _serial = TEST_LOCK.lock();
    let disk: Arc<dyn BlockDevice> = Arc::new(MemoryDisk(Mutex::new(vec![0; BLOCKS * BLOCK_SZ])));
    EasyFileSystem::create(disk.clone(), BLOCKS as u32, 1);
    let fault = Arc::new(WriteFault {
        disk: disk.clone(),
        failed: AtomicBool::new(false),
    });
    assert!(try_mount(fault.clone()).is_ok());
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
    assert!(try_mount(disk).is_ok());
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
    let disk: Arc<dyn BlockDevice> = Arc::new(MemoryDisk(Mutex::new(vec![0; 32 * 1024 * 1024])));
    let fs = EasyFileSystem::create(disk.clone(), BLOCKS as u32, 1);
    let seed = EasyFileSystem::root_inode(&fs);
    seed.mkdir_checked("empty").unwrap();
    seed.create_checked("note")
        .unwrap()
        .try_write_at(0, b"abc")
        .unwrap();
    try_sync().unwrap();
    assert!(try_mount(Arc::new(ReadOnlyDisk(disk.clone()))).is_ok());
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
    try_sync().unwrap();
    assert_eq!(statfs(0).unwrap(), before);
    assert!(try_mount(disk).is_ok());
    assert_eq!(open("note", 1 | APPEND).unwrap().write(b"d"), Ok(1));
}

#[test]
fn mapped_reads_pin_the_inode_without_owning_a_cursor() {
    let _serial = TEST_LOCK.lock();
    let disk = Arc::new(MemoryDisk(Mutex::new(vec![0; BLOCKS * BLOCK_SZ])));
    let fs = EasyFileSystem::create(disk, BLOCKS as u32, 1);
    *ROOT.lock() = Some(Arc::new(EasyFileSystem::root_inode(&fs)));
    // The directory retains its first block for slot reuse after detach.
    drop(open("seed", CREATE | 1).unwrap());
    let before = statfs(0).unwrap();
    let mut writer = open("source", CREATE | 1).unwrap();
    assert!(matches!(writer.mapping(), Err(mini_abi::EBADF)));
    writer.write(b"abcxyz").unwrap();
    drop(writer);
    let mut reader = open("source", 0).unwrap();
    let mut first = [0; 1];
    reader.read(&mut first).unwrap();
    let mapping = reader.mapping().unwrap();
    let child = mapping.clone();
    let mut bytes = [0; 3];
    assert_eq!(mapping.read_at(3, &mut bytes), Ok(3));
    assert_eq!(&bytes, b"xyz");
    assert_eq!(reader.offset, 1);
    assert_eq!(statfs(1).unwrap().open_descriptions, 1);
    assert_eq!(
        mapping.read_at(usize::MAX, &mut bytes),
        Err(mini_abi::EINVAL)
    );
    drop(reader);
    unlink("source").unwrap();
    let pinned = statfs(0).unwrap();
    assert_eq!(pinned.open_descriptions, 0);
    assert_eq!(pinned.unlinked_files, 1);
    assert_eq!(pinned.logical_bytes, before.logical_bytes + 6);
    drop(mapping);
    assert_eq!(child.read_at(0, &mut bytes), Ok(3));
    assert_eq!(&bytes, b"abc");
    drop(child);
    let after = statfs(0).unwrap();
    assert_eq!(after.unlinked_files, 0);
    assert_eq!(after.free_data_blocks, before.free_data_blocks);
    assert_eq!(after.free_inodes, before.free_inodes);
}

#[test]
fn file_access_modes_validation_eof_and_growth_limits() {
    let _serial = TEST_LOCK.lock();
    let disk: Arc<dyn BlockDevice> = Arc::new(MemoryDisk(Mutex::new(vec![0; 32 * 1024 * 1024])));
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
    let disk: Arc<dyn BlockDevice> = Arc::new(MemoryDisk(Mutex::new(vec![0; 32 * 1024 * 1024])));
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

// Snapshot the durable device while the file is still open, before Drop runs.
fn formatted_journal() -> Arc<MemoryDisk> {
    use easy_fs::journal::{empty_control, HOME, VOLUME_BLOCKS};
    let source = Arc::new(MemoryDisk(Mutex::new(vec![0; BLOCKS * BLOCK_SZ])));
    EasyFileSystem::create(source.clone(), BLOCKS as u32, 1);
    easy_fs::try_block_cache_sync_all().unwrap();
    let mut bytes = vec![0; VOLUME_BLOCKS * BLOCK_SZ];
    bytes[..BLOCK_SZ].copy_from_slice(&empty_control());
    bytes[HOME * BLOCK_SZ..].copy_from_slice(&source.0.lock());
    Arc::new(MemoryDisk(Mutex::new(bytes)))
}

#[test]
fn journal_reaps_open_unlinked_inode_only_after_restart() {
    use easy_fs::journal::{Journal, Transactions};
    let _serial = TEST_LOCK.lock();
    let raw = formatted_journal();
    let volume = Arc::new(Journal::open(raw.clone()).unwrap());
    try_mount(volume.clone()).unwrap();
    drop(open("warm", 1 | CREATE).unwrap());
    unlink("warm").unwrap();
    let initial = statfs(0).unwrap();
    let mut file = open("lost", 2 | CREATE).unwrap();
    let data = vec![0x51; 158 * BLOCK_SZ];
    assert_eq!(file.write(&data), Ok(data.len()));
    let id = file.object.inode.inode_id();
    unlink("lost").unwrap();
    assert!(volume.orphans().unwrap().contains(&(id as u16)));
    assert_eq!(file.write(b"still open"), Ok(10));
    let snapshot = Arc::new(MemoryDisk(Mutex::new(raw.0.lock().clone())));
    drop(file);
    check_close().unwrap();
    assert_eq!(statfs(0).unwrap(), initial);
    let readonly = Arc::new(ReadOnlyDisk(snapshot.clone()));
    let old = root();
    assert_eq!(
        try_mount(Arc::new(Journal::open(readonly).unwrap())),
        Err(mini_abi::EROFS)
    );
    assert!(Arc::ptr_eq(&old, &root()));
    let reboot = Arc::new(Journal::open(snapshot.clone()).unwrap());
    try_mount(reboot.clone()).unwrap();
    assert!(reboot.orphans().unwrap().iter().all(|n| *n == 0));
    assert!(matches!(open("lost", 0), Err(mini_abi::ENOENT)));
    assert_eq!(statfs(0).unwrap(), initial);
    assert!(
        raw.0.lock()[easy_fs::journal::HOME * BLOCK_SZ..]
            == snapshot.0.lock()[easy_fs::journal::HOME * BLOCK_SZ..]
    );
}

#[test]
fn journal_rejects_a_live_inode_in_orphan_list_before_reclamation() {
    use easy_fs::journal::{Journal, Transactions};
    let _serial = TEST_LOCK.lock();
    let raw = formatted_journal();
    let volume = Arc::new(Journal::open(raw.clone()).unwrap());
    try_mount(volume.clone()).unwrap();
    let live = open("keep", 2 | CREATE).unwrap();
    let id = live.object.inode.inode_id();
    drop(live);
    volume.set_orphan(id, true).unwrap();
    volume.commit().unwrap();
    let before = raw.0.lock().clone();
    assert_eq!(
        try_mount(Arc::new(Journal::open(raw.clone()).unwrap())),
        Err(mini_abi::EIO)
    );
    assert!(before == *raw.0.lock());
}

#[cfg(feature = "mapped-pages")]
#[test]
fn mapped_writeback_is_positional_and_cannot_grow_or_retarget_the_inode() {
    let _serial = TEST_LOCK.lock();
    let disk = Arc::new(MemoryDisk(Mutex::new(vec![0; BLOCKS * BLOCK_SZ])));
    let fs = EasyFileSystem::create(disk, BLOCKS as u32, 1);
    *ROOT.lock() = Some(Arc::new(EasyFileSystem::root_inode(&fs)));
    let mut f = open("mapped", CREATE | 2).unwrap();
    assert_eq!(f.write(b"abc"), Ok(3));
    let reader = open("mapped", 0).unwrap().mapping().unwrap();
    assert_eq!(reader.write_back(0, b"zzz"), Err(mini_abi::EBADF));
    let pin = f.mapping().unwrap();
    assert_eq!(pin.write_back(1, b"12345"), Ok(2));
    assert_eq!(f.stat().unwrap().size_bytes, 3);
    assert_eq!(f.offset, 3);
    assert_eq!(pin.write_back(3, b"x"), Err(mini_abi::EIO));
    unlink("mapped").unwrap();
    let mut new = open("mapped", CREATE | 2).unwrap();
    new.write(b"new").unwrap();
    drop(f);
    assert_eq!(pin.write_back(0, b"z"), Ok(1));
    let mut bytes = [0; 3];
    reader.read_at(0, &mut bytes).unwrap();
    assert_eq!(&bytes, b"z12");
    new.mapping().unwrap().read_at(0, &mut bytes).unwrap();
    assert_eq!(&bytes, b"new");
}

#[cfg(feature = "mapped-pages")]
#[test]
fn mapped_writeback_unmap_reports_only_its_own_final_reclaim() {
    let _serial = TEST_LOCK.lock();
    let disk = Arc::new(MemoryDisk(Mutex::new(vec![0; BLOCKS * BLOCK_SZ])));
    EasyFileSystem::create(disk.clone(), BLOCKS as u32, 1);
    let device = Arc::new(WriteFault {
        disk,
        failed: AtomicBool::new(false),
    });
    try_mount(device.clone()).unwrap();
    let mut file = open("gone", CREATE | 2).unwrap();
    file.write(b"pinned").unwrap();
    let pin = file.mapping().unwrap();
    unlink("gone").unwrap();
    drop(file);
    check_close().unwrap();

    // An earlier failed exit must survive both a rejected range and an
    // unrelated successful unmap, even if a later final pin also fails.
    FileMapping::defer_error();
    assert_eq!(
        release_mappings(|| Err(mini_abi::EINVAL)),
        Err(mini_abi::EINVAL)
    );
    release_mappings(|| Ok(())).unwrap();
    device.failed.store(true, Ordering::Relaxed);
    let released = release_mappings(|| {
        drop(pin);
        Ok(())
    });
    device.failed.store(false, Ordering::Relaxed);
    assert_eq!(released, Err(mini_abi::EIO));
    assert_eq!(try_sync(), Err(mini_abi::EIO));
    try_sync().unwrap();
}

// A complete cache mutation is visible even when device writeback fails.
// Neither the file cursor nor unrelated mapped bytes participate in it.
#[cfg(feature = "mapped-pages")]
#[test]
fn mapped_writeback_failure_keeps_cached_prefix_and_cursor_in_agreement() {
    struct Resident(Mutex<[u8; 4]>);
    impl MappedPages for Resident {
        fn writeback(&self) -> Result<(), isize> {
            panic!("ordinary I/O must not flush unrelated mapped bytes")
        }

        fn overlay(&self, offset: usize, dst: &mut [u8]) {
            dst.copy_from_slice(&self.0.lock()[offset..offset + dst.len()]);
        }

        fn update(&self, offset: usize, bytes: &[u8], _old_size: usize) {
            self.0.lock()[offset..offset + bytes.len()].copy_from_slice(bytes);
        }
    }

    let _serial = TEST_LOCK.lock();
    let raw = Arc::new(MemoryDisk(Mutex::new(vec![0; BLOCKS * BLOCK_SZ])));
    EasyFileSystem::create(raw.clone(), BLOCKS as u32, 1);
    let device = Arc::new(WriteFault {
        disk: raw.clone(),
        failed: AtomicBool::new(false),
    });
    try_mount(device.clone()).unwrap();
    open("data", CREATE | 2).unwrap().write(b"abc").unwrap();
    let mut file = open("data", 2).unwrap();
    let pin = file.mapping().unwrap();
    // The last byte is outside EOF. The middle byte was dirtied by the VM.
    let pages: Arc<dyn MappedPages> = Arc::new(Resident(Mutex::new(*b"aMc!")));
    pin.attach(&pages);
    let mut buf = [0; 4];
    device.failed.store(true, Ordering::Relaxed);
    let result = file.write(b"X");
    device.failed.store(false, Ordering::Relaxed);
    assert_eq!(result, Err(mini_abi::EIO));
    assert_eq!(file.offset, 0);
    assert_eq!(pin.0.inode.try_read_at(0, &mut buf), Ok(3));
    assert_eq!(&buf[..3], b"Xbc");
    assert_eq!(pin.read_at(0, &mut buf), Ok(3));
    assert_eq!(&buf[..3], b"XMc");
    let mut append = open("data", 2 | APPEND).unwrap();
    device.failed.store(true, Ordering::Relaxed);
    let result = append.write(b"Y");
    device.failed.store(false, Ordering::Relaxed);
    assert_eq!(result, Err(mini_abi::EIO));
    assert_eq!(append.offset, 0);
    assert_eq!(file.read(&mut buf), Ok(4));
    assert_eq!(&buf, b"XMcY");
    try_sync().unwrap();
    drop((pages, pin, append, file));
    try_mount(Arc::new(ReadOnlyDisk(raw))).unwrap();
    let mut check = open("data", 0).unwrap();
    assert_eq!(check.read(&mut buf), Ok(4));
    // The mock mapping has no automatic writeback. Only X and Y came from fd writes.
    assert_eq!(&buf, b"XbcY");
    // Rejecting a mutation before it starts must never publish a new byte.
    assert_eq!(
        check.object.inode.try_write_at_with(0, b"!", |_| {
            panic!("read-only write reached the page cache")
        }),
        Err(FsError::ReadOnly)
    );
}
