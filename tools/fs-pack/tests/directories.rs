use easy_fs::{BlockDevice, EasyFileSystem, FsError, Inode, BLOCK_SZ};
use std::sync::{Arc, Mutex};

struct MemoryDisk(Mutex<Vec<[u8; BLOCK_SZ]>>);
impl BlockDevice for MemoryDisk {
    fn read_block(&self, b: usize, out: &mut [u8]) {
        out.copy_from_slice(&self.0.lock().unwrap()[b]);
    }
    fn write_block(&self, b: usize, data: &[u8]) {
        self.0.lock().unwrap()[b].copy_from_slice(data);
    }
}
fn root() -> Inode {
    let dev: Arc<dyn BlockDevice> = Arc::new(MemoryDisk(Mutex::new(vec![[0; BLOCK_SZ]; 1800])));
    EasyFileSystem::root_inode(&EasyFileSystem::create(dev, 1800, 1))
}
#[test]
fn new_directory_accepts_children_and_hides_parent_record() {
    let root = root();
    let work = root.mkdir_checked("work").unwrap();
    assert!(work.is_dir());
    assert_eq!(work.parent_id(), Ok(0));
    assert_eq!(root.parent_id(), Ok(0));
    assert!(work.ls().is_empty());
    let child = work.create_checked("note");
    assert!(
        child.is_ok(),
        "a newly created directory must accept a child, got {:?}",
        child.err()
    );
    assert_eq!(work.ls(), vec!["note"]);
}

#[test]
fn persistent_parent_root_zero_is_never_reused_as_free_slot() {
    let root = root();
    let work = root.mkdir_checked("work").unwrap();
    // inode 0 in the reserved entry is live, unlike an empty tombstone.
    for name in ["one", "two", "three"] {
        work.create_checked(name).unwrap();
    }
    assert_eq!(work.ls(), vec!["one", "two", "three"]);
    work.detach("two").unwrap().reclaim().unwrap();
    work.create_checked("again").unwrap();
    assert_eq!(work.ls(), vec!["one", "again", "three"]);
    assert_eq!(work.parent_id(), Ok(root.inode_id()));
    let sub = work.mkdir_checked("sub").unwrap();
    assert_eq!(sub.parent_id(), Ok(work.inode_id()));
    assert_eq!(
        sub.inode_by_id(sub.parent_id().unwrap())
            .unwrap()
            .inode_id(),
        work.inode_id()
    );
}

#[test]
fn type_errors_do_not_change_names_content_or_bitmaps() {
    let root = root();
    let dir = root.mkdir_checked("dir").unwrap();
    let file = root.create_checked("file").unwrap();
    file.try_write_at(0, b"keep").unwrap();
    dir.create_checked("child").unwrap();
    let before = root.space_info();
    assert_eq!(root.detach("dir").err(), Some(FsError::IsDir));
    assert_eq!(root.remove_dir_checked("dir"), Err(FsError::NotEmpty));
    assert_eq!(root.remove_dir_checked("file"), Err(FsError::NotDir));
    assert_eq!(file.mkdir_checked("x").err(), Some(FsError::NotDir));
    assert_eq!(file.create_checked("x").err(), Some(FsError::NotDir));
    assert_eq!(file.parent_id(), Err(FsError::NotDir));
    assert!(file.find("x").is_none());
    assert_eq!(dir.try_clear(), Err(FsError::IsDir));
    assert_eq!(dir.try_write_at(0, b"bad"), Err(FsError::IsDir));
    assert_eq!(root.mkdir_checked("dir").err(), Some(FsError::Exists));
    for name in [".", "..", "", "bad/name"] {
        assert_eq!(root.mkdir_checked(name).err(), Some(FsError::Invalid));
        assert_eq!(root.remove_dir_checked(name), Err(FsError::Invalid));
    }
    assert_eq!(root.space_info(), before);
    let mut bytes = [0; 4];
    file.read_at(0, &mut bytes);
    assert_eq!(&bytes, b"keep");
    assert_eq!(root.ls(), vec!["dir", "file"]);
}

#[test]
fn both_directory_index_levels_and_inode_reclaim_exactly() {
    let root = root();
    root.mkdir_checked("warm").unwrap();
    root.remove_dir_checked("warm").unwrap();
    let before = root.space_info();
    let dir = root.mkdir_checked("large").unwrap();
    let id = dir.inode_id();
    // 2511 entries consume 157 data blocks, single and double indirect indices.
    for index in 0..2510 {
        dir.create_checked(&format!("f{index}")).unwrap();
    }
    assert_eq!(dir.ls().len(), 2510);
    assert_eq!(
        before.free_data_blocks - root.space_info().free_data_blocks,
        160
    );
    for index in 0..2510 {
        dir.detach(&format!("f{index}")).unwrap().reclaim().unwrap();
    }
    assert!(dir.ls().is_empty());
    root.remove_dir_checked("large").unwrap();
    assert_eq!(root.space_info(), before);
    assert_eq!(root.inode_by_id(id).err(), Some(FsError::Corrupt));
    for round in 0..100 {
        let dir = root.mkdir_checked("again").unwrap();
        assert_eq!(dir.inode_id(), id);
        let child = dir.create_checked("note").unwrap();
        child.try_write_at(0, &[round as u8; 1024]).unwrap();
        dir.detach("note").unwrap().reclaim().unwrap();
        root.remove_dir_checked("again").unwrap();
        assert_eq!(root.space_info(), before);
    }
}

#[test]
fn child_allocation_and_parent_growth_natural_enospc_roll_back() {
    for blocks in [1027, 1028] {
        let dev: Arc<dyn BlockDevice> =
            Arc::new(MemoryDisk(Mutex::new(vec![[0; BLOCK_SZ]; blocks])));
        let root = EasyFileSystem::root_inode(&EasyFileSystem::create(dev, blocks as u32, 1));
        let before = root.space_info();
        assert_eq!(root.mkdir_checked("fail").err(), Some(FsError::NoSpace));
        assert_eq!(root.space_info(), before);
        assert!(root.find("fail").is_none());
        assert_eq!(root.size(), 0);
    }
}

#[cfg(feature = "directory-test")]
#[test]
fn actual_allocation_failures_are_single_shot_and_transactional() {
    use easy_fs::allocation_failure::{arm, finish};
    for fail_after in 0..3 {
        let root = root();
        // Root growth is required after 16 entries; child parent record is first.
        for index in 0..16 {
            root.create_checked(&format!("f{index}")).unwrap();
        }
        let before = root.space_info();
        let size = root.size();
        let names = root.ls();
        arm(fail_after);
        assert_eq!(root.mkdir_checked("new").err(), Some(FsError::NoSpace));
        assert_eq!(finish(), (fail_after + 1, true));
        assert_eq!(root.space_info(), before);
        assert_eq!(root.size(), size);
        assert_eq!(root.ls(), names);
        let dir = root.mkdir_checked("new").unwrap();
        assert_eq!(dir.parent_id(), Ok(0));
        root.remove_dir_checked("new").unwrap();
    }
    let root = root();
    arm(0);
    assert_eq!(root.mkdir_checked("fail").err(), Some(FsError::NoSpace));
    root.mkdir_checked("retry").unwrap();
    assert_eq!(finish(), (4, true));
}

#[cfg(feature = "directory-test")]
#[test]
fn parent_index_preparation_failure_returns_every_prepared_block() {
    use easy_fs::allocation_failure::{arm, finish};
    // Crossing into single and double indirect directories requests multiple
    // parent blocks. Failure after partial preparation must return all of them.
    for (entries, fail_after) in [(448, 3), (2496, 3), (2496, 4)] {
        let root = root();
        for index in 0..entries {
            root.create_checked(&format!("f{index}")).unwrap();
        }
        let before = root.space_info();
        let size = root.size();
        arm(fail_after);
        assert_eq!(root.mkdir_checked("new").err(), Some(FsError::NoSpace));
        assert_eq!(finish(), (fail_after + 1, true));
        assert_eq!(root.space_info(), before);
        assert_eq!(root.size(), size);
        assert_eq!(root.ls().len(), entries);
        assert!(root.find("new").is_none());
        let retry = root.mkdir_checked("new").unwrap();
        assert_eq!(retry.parent_id(), Ok(0));
    }
}

#[test]
fn nested_file_detach_recreate_preserves_old_identity_and_reclaims_once() {
    let root = root();
    let a = root.mkdir_checked("a").unwrap();
    let b = root.mkdir_checked("b").unwrap();
    let old = a.create_checked("same").unwrap();
    old.try_write_at(0, b"old").unwrap();
    let other = b.create_checked("same").unwrap();
    other.try_write_at(0, b"other").unwrap();
    let dead = a.detach("same").unwrap();
    let new = a.create_checked("same").unwrap();
    new.try_write_at(0, b"new").unwrap();
    assert_ne!(old.inode_id(), new.inode_id());
    let mut bytes = [0; 3];
    old.read_at(0, &mut bytes);
    assert_eq!(&bytes, b"old");
    new.read_at(0, &mut bytes);
    assert_eq!(&bytes, b"new");
    assert_eq!(other.size(), 5);
    let before = root.space_info();
    dead.reclaim().unwrap();
    assert_eq!(root.space_info().free_inodes, before.free_inodes + 1);
    assert_eq!(
        root.space_info().free_data_blocks,
        before.free_data_blocks + 1
    );
}

#[test]
fn allocation_exhaustion_is_atomic_and_freed_inode_can_retry() {
    let root = root();
    for index in 0..4095 {
        root.create_checked(&format!("f{index}")).unwrap();
    }
    let before = root.space_info();
    assert_eq!(before.free_inodes, 0);
    assert_eq!(root.mkdir_checked("full").err(), Some(FsError::NoSpace));
    assert_eq!(root.space_info(), before);
    assert!(root.find("full").is_none());
    let old = root.detach("f0").unwrap();
    let id = old.inode_id();
    old.reclaim().unwrap();
    let retry = root.mkdir_checked("full").unwrap();
    assert_eq!(retry.inode_id(), id);
    assert_eq!(retry.parent_id(), Ok(0));
}
