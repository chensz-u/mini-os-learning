use easy_fs::FsError;
use easy_fs::{BlockDevice, EasyFileSystem, BLOCK_SZ};
use std::sync::{Arc, Mutex};
#[test]
fn detach_delays_reclaim_and_reuses_slot() {
    let dev = disk(1200);
    let fs = EasyFileSystem::create(dev.clone(), 1200, 1);
    let root = EasyFileSystem::root_inode(&fs);
    let old = root.create_checked("x").unwrap();
    old.try_write_at(0, b"old").unwrap();
    let used = root.space_info();
    let detached = root.detach("x").unwrap();
    assert_eq!(detached.inode_id(), old.inode_id());
    assert!(root.find("x").is_none());
    assert!(root.ls().is_empty());
    assert_eq!(used, root.space_info());
    let new = root.create_checked("x").unwrap();
    assert_ne!(new.inode_id(), old.inode_id());
    new.try_write_at(0, b"new").unwrap();
    let mut bytes = [0; 3];
    old.read_at(0, &mut bytes);
    assert_eq!(&bytes, b"old");
    detached.reclaim().unwrap();
    assert_eq!(root.create_checked("y").unwrap().inode_id(), old.inode_id());
    assert_eq!(root.detach("missing").err(), Some(FsError::NotFound));
}
struct MemoryDisk(Mutex<Vec<[u8; BLOCK_SZ]>>);
impl BlockDevice for MemoryDisk {
    fn read_block(&self, b: usize, out: &mut [u8]) {
        out.copy_from_slice(&self.0.lock().unwrap()[b]);
    }
    fn write_block(&self, b: usize, data: &[u8]) {
        self.0.lock().unwrap()[b].copy_from_slice(data);
    }
}
fn disk(n: usize) -> Arc<dyn BlockDevice> {
    Arc::new(MemoryDisk(Mutex::new(vec![[0; BLOCK_SZ]; n])))
}
#[test]
fn cache_separates_devices() {
    let a = disk(1030);
    let fa = EasyFileSystem::create(a, 1030, 1);
    let ra = EasyFileSystem::root_inode(&fa);
    ra.create("old").unwrap();
    let b = disk(1030);
    let fb = EasyFileSystem::create(b, 1030, 1);
    let rb = EasyFileSystem::root_inode(&fb);
    rb.create("new").unwrap();
    assert_eq!(ra.ls(), vec!["old"]);
    assert_eq!(rb.ls(), vec!["new"]);
}
#[test]
fn all_index_levels_reclaim_and_warmed_hundred_rounds() {
    let dev = disk(1600);
    let fs = EasyFileSystem::create(dev, 1600, 1);
    let root = EasyFileSystem::root_inode(&fs);
    root.create_checked("slot").unwrap();
    root.detach("slot").unwrap().reclaim().unwrap();
    let base = root.space_info();
    let root_size = root.size();
    for count in [0, 1, 28, 29, 156, 157, 284, 285] {
        let f = root.create_checked("file").unwrap();
        let data = vec![0x5a; count * BLOCK_SZ];
        f.try_write_at(0, &data).unwrap();
        let indices = usize::from(count > 28)
            + usize::from(count > 156) * (1 + (count.saturating_sub(156) + 127) / 128);
        assert_eq!(
            base.free_data_blocks - root.space_info().free_data_blocks,
            count + indices
        );
        let dead = root.detach("file").unwrap();
        assert_eq!(dead.size(), data.len());
        dead.reclaim().unwrap();
        assert_eq!(base, root.space_info());
    }
    for round in 0..100 {
        let f = root.create_checked("file").unwrap();
        assert_eq!(f.inode_id(), 1);
        f.try_write_at(0, &vec![round as u8; 157 * BLOCK_SZ])
            .unwrap();
        root.detach("file").unwrap().reclaim().unwrap();
        assert_eq!(base, root.space_info());
        assert_eq!(root_size, root.size());
    }
}
#[test]
fn true_tail_and_growth_failure_leave_existing_content_and_retry() {
    let dev = disk(1031);
    let fs = EasyFileSystem::create(dev, 1031, 1);
    let root = EasyFileSystem::root_inode(&fs);
    let f = root.create_checked("f").unwrap();
    let fill = root.create_checked("fill").unwrap();
    f.try_write_at(0, b"old").unwrap();
    let initial = root.space_info();
    assert_eq!(initial.data_blocks, 4);
    fill.try_write_at(0, &vec![7; 2 * BLOCK_SZ]).unwrap();
    let full = root.space_info();
    assert_eq!(full.free_data_blocks, 0);
    assert_eq!(
        f.try_write_at(0, &vec![9; 2 * BLOCK_SZ]),
        Err(FsError::NoSpace)
    );
    assert_eq!(f.size(), 3);
    let mut out = [0; 3];
    f.read_at(0, &mut out);
    assert_eq!(&out, b"old");
    assert_eq!(full, root.space_info());
    fill.try_clear().unwrap();
    assert_eq!(f.try_write_at(0, &vec![9; 2 * BLOCK_SZ]), Ok(2 * BLOCK_SZ));
}
#[test]
fn index_enospc_rolls_back_every_reserved_block_then_same_inode_retries() {
    let dev = disk(1200);
    let fs = EasyFileSystem::create(dev, 1200, 1);
    let root = EasyFileSystem::root_inode(&fs);
    let f = root.create_checked("f").unwrap();
    let fill = root.create_checked("fill").unwrap();
    f.try_write_at(0, &vec![3; 28 * BLOCK_SZ]).unwrap();
    let free = root.space_info().free_data_blocks; // Consume all but one; crossing direct needs data plus index.
    let mut n = 0;
    while root.space_info().free_data_blocks > 1 {
        fill.try_write_at(n * BLOCK_SZ, &[4; BLOCK_SZ]).unwrap();
        n += 1;
    }
    assert!(free > 1);
    let before = root.space_info();
    assert_eq!(
        f.try_write_at(28 * BLOCK_SZ, &[5; BLOCK_SZ]),
        Err(FsError::NoSpace)
    );
    assert_eq!(before, root.space_info());
    assert_eq!(f.size(), 28 * BLOCK_SZ);
    fill.try_clear().unwrap();
    assert_eq!(f.try_write_at(28 * BLOCK_SZ, &[5; BLOCK_SZ]), Ok(BLOCK_SZ));
}
#[test]
fn directory_expansion_failure_returns_inode_and_reuses_tombstone() {
    let dev = disk(1028);
    let fs = EasyFileSystem::create(dev, 1028, 1);
    let root = EasyFileSystem::root_inode(&fs);
    for i in 0..16 {
        root.create_checked(&format!("f{i}")).unwrap();
    }
    let before = root.space_info();
    assert_eq!(before.free_data_blocks, 0);
    assert_eq!(
        root.create_checked("overflow").err(),
        Some(FsError::NoSpace)
    );
    assert_eq!(before, root.space_info());
    assert_eq!(root.size(), BLOCK_SZ);
    assert_eq!(root.ls().len(), 16);
    root.detach("f0").unwrap().reclaim().unwrap();
    let f = root.create_checked("retry").unwrap();
    assert_eq!(f.inode_id(), 1);
    assert_eq!(before, root.space_info());
}
#[test]
fn inode_exhaustion_rolls_back_and_recovers_one_slot() {
    let dev = disk(1400);
    let fs = EasyFileSystem::create(dev, 1400, 1);
    let root = EasyFileSystem::root_inode(&fs);
    for i in 1..4096 {
        root.create_checked(&format!("f{i}")).unwrap();
    }
    let before = root.space_info();
    assert_eq!(before.free_inodes, 0);
    assert_eq!(
        root.create_checked("exhausted").err(),
        Some(FsError::NoSpace)
    );
    assert_eq!(before, root.space_info());
    root.detach("f1").unwrap().reclaim().unwrap();
    assert_eq!(root.create_checked("retry").unwrap().inode_id(), 1);
    assert_eq!(before, root.space_info());
}
#[test]
fn unchanged_format_reopens_tombstones_new_contents_and_survivors() {
    let dev = disk(1200);
    let fs = EasyFileSystem::create(dev.clone(), 1200, 1);
    let root = EasyFileSystem::root_inode(&fs);
    root.create("survivor").unwrap().write_at(0, b"persist");
    root.create("gone").unwrap().write_at(0, b"old");
    root.detach("gone").unwrap().reclaim().unwrap();
    root.create("gone").unwrap().write_at(0, b"new");
    let before = root.space_info();
    easy_fs::block_cache_sync_all();
    let reopened = EasyFileSystem::open(dev);
    let r = EasyFileSystem::root_inode(&reopened);
    assert_eq!(before, r.space_info());
    let mut data = [0; 7];
    assert_eq!(r.find("survivor").unwrap().read_at(0, &mut data), 7);
    assert_eq!(&data, b"persist");
    let mut data = [0; 3];
    r.find("gone").unwrap().read_at(0, &mut data);
    assert_eq!(&data, b"new");
    assert_eq!(root.create_checked("").err(), Some(FsError::Invalid));
    assert_eq!(root.create_checked("survivor").err(), Some(FsError::Exists));
    assert_eq!(root.reclaim(), Err(FsError::Invalid));
}
#[test]
fn double_indirect_enospc_preserves_content_and_retries_after_release() {
    let dev = disk(1400);
    let fs = EasyFileSystem::create(dev, 1400, 1);
    let root = EasyFileSystem::root_inode(&fs);
    let f = root.create_checked("f").unwrap();
    let fill = root.create_checked("fill").unwrap();
    f.try_write_at(0, &vec![6; 156 * BLOCK_SZ]).unwrap();
    let mut n = 0;
    while root.space_info().free_data_blocks > 2 {
        fill.try_write_at(n * BLOCK_SZ, &[4; BLOCK_SZ]).unwrap();
        n += 1;
    }
    let before = root.space_info();
    assert_eq!(
        f.try_write_at(156 * BLOCK_SZ, &[9; BLOCK_SZ]),
        Err(FsError::NoSpace)
    );
    assert_eq!(before, root.space_info());
    assert_eq!(f.size(), 156 * BLOCK_SZ);
    let mut byte = [0];
    f.read_at(155 * BLOCK_SZ, &mut byte);
    assert_eq!(byte, [6]);
    fill.try_clear().unwrap();
    assert_eq!(f.try_write_at(156 * BLOCK_SZ, &[9; BLOCK_SZ]), Ok(BLOCK_SZ));
}
#[test]
fn independent_legacy_bytes_mount_without_reformatting() {
    // Exact pre-existing layout: 24-byte superblock, 128-byte inode, 32-byte dirent.
    let disk = Arc::new(MemoryDisk(Mutex::new(vec![[0; BLOCK_SZ]; 1030])));
    {
        let mut blocks = disk.0.lock().unwrap();
        for (i, value) in [0x3b800001u32, 1030, 1, 1024, 1, 3].into_iter().enumerate() {
            blocks[0][i * 4..i * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        blocks[1][0] = 3; // root and legacy file inode
        blocks[1026][0] = 3; // root directory and legacy data
        blocks[2][0..4].copy_from_slice(&32u32.to_le_bytes());
        blocks[2][4..8].copy_from_slice(&1027u32.to_le_bytes());
        blocks[2][124] = 1; // Directory
        blocks[2][128..132].copy_from_slice(&6u32.to_le_bytes());
        blocks[2][132..136].copy_from_slice(&1028u32.to_le_bytes());
        blocks[1027][0..6].copy_from_slice(b"legacy");
        blocks[1027][28..32].copy_from_slice(&1u32.to_le_bytes());
        blocks[1028][0..6].copy_from_slice(b"before");
    }
    let dev: Arc<dyn BlockDevice> = disk;
    let fs = EasyFileSystem::open(dev.clone());
    let root = EasyFileSystem::root_inode(&fs);
    let mut bytes = [0; 6];
    root.find("legacy").unwrap().read_at(0, &mut bytes);
    assert_eq!(&bytes, b"before");
    assert_eq!(root.space_info().free_data_blocks, 1);
    root.detach("legacy").unwrap().reclaim().unwrap();
    let f = root.create_checked("legacy").unwrap();
    f.try_write_at(0, b"after!").unwrap();
    easy_fs::block_cache_sync_all();
    let reopened = EasyFileSystem::open(dev);
    let root = EasyFileSystem::root_inode(&reopened);
    root.find("legacy").unwrap().read_at(0, &mut bytes);
    assert_eq!(&bytes, b"after!");
    assert_eq!(root.space_info().free_data_blocks, 1);
}
