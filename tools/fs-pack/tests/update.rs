use easy_fs::{block_cache_sync_all, BlockDevice, EasyFileSystem, BLOCK_SZ};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Arc, Mutex};

struct Scratch(PathBuf);
impl Scratch {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("mini-os-update-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir(dir.join("apps")).unwrap();
        fs::write(dir.join("apps/hello"), b"\x7fELFold").unwrap();
        let output = pack(&dir.join("disk.img"), &dir.join("apps"), &[]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        Self(dir)
    }
    fn image(&self) -> PathBuf {
        self.0.join("disk.img")
    }
    fn apps(&self) -> PathBuf {
        self.0.join("apps")
    }
}

#[test]
fn update_clean_journal_preserves_user_data_and_rejects_unrecovered_volumes() {
    let tmp = Scratch::new("journal");
    file(&tmp.image(), "mine", Some("my own work"));
    let target = tmp.0.join("journal.img");
    let copy = Command::new(env!("CARGO_BIN_EXE_fs-pack"))
        .arg(tmp.image())
        .arg("--journal-copy")
        .arg(&target)
        .output()
        .unwrap();
    assert!(copy.status.success());
    fs::write(tmp.apps().join("hello"), b"\x7fELFnew journal app").unwrap();
    let update = || pack(&target, &tmp.apps(), &["--update"]);
    let applied = update();
    assert!(applied.status.success(), "{:?}", applied);
    let bytes = fs::read(&target).unwrap();
    assert_eq!(bytes.len(), 34 * 1024 * 1024);
    let extracted = tmp.0.join("after.img");
    fs::write(&extracted, &bytes[2 * 1024 * 1024..]).unwrap();
    for (name, expected) in [("hello", "new journal app"), ("mine", "my own work")] {
        assert!(String::from_utf8_lossy(&file(&extracted, name, None).stdout).contains(expected));
    }
    for offset in [0, 512, 2 * 1024 * 1024] {
        let mut broken = bytes.clone();
        broken[offset] ^= 1;
        fs::write(&target, &broken).unwrap();
        assert!(!update().status.success());
        assert!(fs::read(&target).unwrap() == broken);
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
fn pack(image: &Path, apps: &Path, options: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fs-pack"))
        .arg(image)
        .arg(apps)
        .args(options)
        .output()
        .unwrap()
}
fn file(image: &Path, name: &str, data: Option<&str>) -> Output {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--ignored", "--exact", "image_file_helper", "--nocapture"])
        .env("UPDATE_TEST_IMAGE", image)
        .env("UPDATE_TEST_NAME", name);
    if let Some(data) = data {
        command.env("UPDATE_TEST_WRITE", data);
    }
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

#[test]
fn update_changes_apps_preserves_user_data_and_adds_commands() {
    let tmp = Scratch::new("preserve");
    file(&tmp.image(), "student.txt", Some("my own work"));
    file(&tmp.image(), "note.txt", Some("keep notes"));
    fs::write(tmp.apps().join("hello"), b"\x7fELFnew and longer").unwrap();
    fs::write(tmp.apps().join("sum"), b"\x7fELFsum").unwrap();
    let output = pack(&tmp.image(), &tmp.apps(), &["--update"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    for (name, expected) in [
        ("hello", "new and longer"),
        ("sum", "sum"),
        ("student.txt", "my own work"),
        ("note.txt", "keep notes"),
    ] {
        assert!(String::from_utf8_lossy(&file(&tmp.image(), name, None).stdout).contains(expected));
    }
    assert_eq!(fs::metadata(tmp.image()).unwrap().len(), 32 * 1024 * 1024);
    fs::write(tmp.apps().join("hello"), b"\x7fELFx").unwrap();
    assert!(pack(&tmp.image(), &tmp.apps(), &["--update"])
        .status
        .success());
    let read = file(&tmp.image(), "hello", None);
    let text = String::from_utf8_lossy(&read.stdout);
    assert!(text.contains("FILE_BYTES=5:"));
    assert!(!text.contains("longer"));
}

#[test]
fn update_refuses_data_name_collision_without_changing_image() {
    let tmp = Scratch::new("collision");
    file(&tmp.image(), "sum", Some("student data"));
    fs::write(tmp.apps().join("sum"), b"\x7fELFapp").unwrap();
    let before = fs::read(tmp.image()).unwrap();
    let output = pack(&tmp.image(), &tmp.apps(), &["--update"]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("data file"));
    assert_eq!(fs::read(tmp.image()).unwrap(), before);
}

#[test]
fn update_rejects_unowned_allocated_block_before_mutating() {
    let tmp = Scratch::new("unowned-block");
    let mut damaged = fs::read(tmp.image()).unwrap();
    // Fixed 32 MiB layout: data bitmap starts at block 1026; last valid
    // data bit has no owner in this two-file fixture.
    let bit = 64493;
    damaged[1026 * BLOCK_SZ + bit / 8] |= 1 << (bit % 8);
    fs::write(tmp.image(), &damaged).unwrap();
    fs::write(tmp.apps().join("hello"), b"\x7fELFreplacement").unwrap();
    let output = pack(&tmp.image(), &tmp.apps(), &["--update"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stderr).contains("check: bitmap"));
    assert_eq!(fs::read(tmp.image()).unwrap(), damaged);
}

fn check_image(path: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fs-pack"))
        .arg(path)
        .arg("--check")
        .output()
        .unwrap()
}

#[test]
fn check_rejects_invalid_enum_in_free_inode_before_it_can_be_reused() {
    let tmp = Scratch::new("free-type");
    let mut damaged = fs::read(tmp.image()).unwrap();
    let offset = 1024 + 3 * 128 + 124;
    damaged[offset..offset + 4].copy_from_slice(&7u32.to_le_bytes());
    fs::write(tmp.image(), &damaged).unwrap();
    // Do not let the old updater reuse this fixture: that would form an
    // invalid Rust enum reference. The raw checker alone safely proves RED.
    let output = check_image(&tmp.image());
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stderr).contains("inode type"));
    fs::write(tmp.apps().join("newapp"), b"\x7fELFnew").unwrap();
    let output = pack(&tmp.image(), &tmp.apps(), &["--update"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stderr).contains("inode type"));
    assert_eq!(fs::read(tmp.image()).unwrap(), damaged);
}

#[test]
fn read_only_check_rejects_structural_corruption_without_panicking_or_writing() {
    let tmp = Scratch::new("check-corruption");
    let original = fs::read(tmp.image()).unwrap();
    let root_block = u32::from_le_bytes(original[1028..1032].try_into().unwrap()) as usize;
    let file_block = u32::from_le_bytes(original[1156..1160].try_into().unwrap()) as usize;
    let cases: Vec<(&str, usize, Vec<u8>, &str)> = vec![
        ("header", 0, 0u32.to_le_bytes().to_vec(), "layout"),
        ("type", 1148, 7u32.to_le_bytes().to_vec(), "inode type"),
        ("size", 1152, u32::MAX.to_le_bytes().to_vec(), "inode shape"),
        (
            "directory-size",
            1024,
            1u32.to_le_bytes().to_vec(),
            "inode shape",
        ),
        (
            "metadata-pointer",
            1156,
            1u32.to_le_bytes().to_vec(),
            "block range",
        ),
        (
            "alias",
            1156,
            (root_block as u32).to_le_bytes().to_vec(),
            "duplicate block",
        ),
        (
            "unused",
            1160,
            (file_block as u32).to_le_bytes().to_vec(),
            "unused pointer",
        ),
        ("free-block", 1026 * BLOCK_SZ, vec![0], "bitmap"),
        ("root-free", BLOCK_SZ, vec![6], "root"),
        ("orphan-inode", BLOCK_SZ, vec![15], "unreachable"),
        (
            "dangling",
            root_block * BLOCK_SZ + 28,
            4096u32.to_le_bytes().to_vec(),
            "unallocated",
        ),
        (
            "cycle",
            root_block * BLOCK_SZ + 28,
            0u32.to_le_bytes().to_vec(),
            "cyclic",
        ),
        (
            "unterminated",
            root_block * BLOCK_SZ,
            vec![b'x'; 28],
            "not terminated",
        ),
        ("bad-encoding", root_block * BLOCK_SZ, vec![255], "encoding"),
        (
            "duplicate-name",
            root_block * BLOCK_SZ + 32,
            original[root_block * BLOCK_SZ..root_block * BLOCK_SZ + 32].to_vec(),
            "duplicate directory name",
        ),
    ];
    for (name, offset, bytes, message) in cases {
        let mut damaged = original.clone();
        damaged[offset..offset + bytes.len()].copy_from_slice(&bytes);
        fs::write(tmp.image(), &damaged).unwrap();
        let output = check_image(&tmp.image());
        assert_eq!(output.status.code(), Some(1), "{name}: {output:?}");
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(
            error.contains(message) && !error.contains("panicked"),
            "{name}: {error}"
        );
        assert_eq!(
            fs::read(tmp.image()).unwrap(),
            damaged,
            "{name}: modified image"
        );
    }
    fs::write(tmp.image(), &original[..1024]).unwrap();
    let output = check_image(&tmp.image());
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("32 MiB"));
}

#[test]
fn read_only_check_accepts_nested_and_indirect_images_and_detects_bad_parent() {
    let tmp = Scratch::new("check-valid");
    let mut app = vec![0x5a; 160 * BLOCK_SZ];
    app[..4].copy_from_slice(b"\x7fELF");
    fs::write(tmp.apps().join("large"), &app).unwrap();
    assert!(pack(&tmp.image(), &tmp.apps(), &["--update"])
        .status
        .success());
    tree(&tmp.image(), "create");
    let before = fs::read(tmp.image()).unwrap();
    let output = check_image(&tmp.image());
    assert!(output.status.success(), "{output:?}");
    assert_eq!(fs::read(tmp.image()).unwrap(), before);
    let large = (1..4096)
        .find(|id| {
            let offset = 1024 + id * 128;
            u32::from_le_bytes(before[offset..offset + 4].try_into().unwrap()) as usize == app.len()
        })
        .unwrap();
    let inode = 1024 + large * 128;
    let single = u32::from_le_bytes(before[inode + 116..inode + 120].try_into().unwrap()) as usize;
    let double = u32::from_le_bytes(before[inode + 120..inode + 124].try_into().unwrap()) as usize;
    let leaf = u32::from_le_bytes(
        before[double * BLOCK_SZ..double * BLOCK_SZ + 4]
            .try_into()
            .unwrap(),
    ) as usize;
    for (offset, value, error) in [
        (single * BLOCK_SZ, 0, "block range"),
        (double * BLOCK_SZ, single, "duplicate block"),
        (double * BLOCK_SZ + 4, leaf, "unused pointer"),
        (leaf * BLOCK_SZ, 65536, "block range"),
        (leaf * BLOCK_SZ + 16, leaf, "unused pointer"),
    ] {
        let mut damaged = before.clone();
        damaged[offset..offset + 4].copy_from_slice(&(value as u32).to_le_bytes());
        fs::write(tmp.image(), &damaged).unwrap();
        let output = check_image(&tmp.image());
        assert_eq!(output.status.code(), Some(1), "offset={offset}: {output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(error),
            "{output:?}"
        );
        assert_eq!(fs::read(tmp.image()).unwrap(), damaged);
    }
    // Find a real non-root directory inode, then break its persisted parent.
    let id = (1..4096)
        .find(|id| {
            let offset = 1024 + id * 128;
            before[BLOCK_SZ + id / 8] & (1 << (id % 8)) != 0
                && u32::from_le_bytes(before[offset + 124..offset + 128].try_into().unwrap()) == 1
        })
        .unwrap();
    let offset = 1024 + id * 128;
    let block = u32::from_le_bytes(before[offset + 4..offset + 8].try_into().unwrap()) as usize;
    let mut damaged = before.clone();
    damaged[block * BLOCK_SZ + 28..block * BLOCK_SZ + 32]
        .copy_from_slice(&(id as u32).to_le_bytes());
    fs::write(tmp.image(), &damaged).unwrap();
    let output = check_image(&tmp.image());
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("parent mismatch"));
    assert_eq!(fs::read(tmp.image()).unwrap(), damaged);
}

fn tree(image: &Path, mode: &str) -> Output {
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "image_tree_helper", "--nocapture"])
        .env("TREE_TEST_IMAGE", image)
        .env("TREE_TEST_MODE", mode)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

#[test]
fn update_counts_names_and_regular_bytes_across_the_entire_tree() {
    for mode in ["entries", "bytes", "oversize", "depth"] {
        let tmp = Scratch::new(&format!("tree-{mode}"));
        tree(&tmp.image(), mode);
        fs::write(tmp.apps().join("newapp"), b"\x7fELFnew").unwrap();
        let before = fs::read(tmp.image()).unwrap();
        let output = pack(&tmp.image(), &tmp.apps(), &["--update"]);
        assert!(
            !output.status.success(),
            "whole-tree {mode} quota must reject update"
        );
        assert_eq!(fs::read(tmp.image()).unwrap(), before);
    }
}

#[test]
fn update_preserves_nested_data_parent_ids_and_directory_type() {
    let tmp = Scratch::new("tree-preserve");
    tree(&tmp.image(), "create");
    let read = || {
        String::from_utf8(tree(&tmp.image(), "read").stdout)
            .unwrap()
            .lines()
            .find_map(|line| line.find("TREE_IDS=").map(|start| &line[start..]))
            .unwrap()
            .to_owned()
    };
    let before = read();
    fs::write(tmp.apps().join("hello"), b"\x7fELFreplacement").unwrap();
    assert!(pack(&tmp.image(), &tmp.apps(), &["--update"])
        .status
        .success());
    let after = read();
    assert_eq!(after, before);
    assert!(after.contains("TREE_DATA=student nested bytes"));
}

#[test]
fn update_at_exact_global_quotas_excludes_directory_metadata() {
    for mode in ["entries", "bytes", "depth8"] {
        let tmp = Scratch::new(&format!("tree-limit-{mode}"));
        tree(&tmp.image(), mode);
        // Same length replacement changes neither global names nor logical bytes.
        fs::write(tmp.apps().join("hello"), b"\x7fELFnew").unwrap();
        let output = pack(&tmp.image(), &tmp.apps(), &["--update"]);
        assert!(
            output.status.success(),
            "exact {mode} quota: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn update_rejects_app_name_clash_with_root_directory_atomically() {
    let tmp = Scratch::new("tree-clash");
    tree(&tmp.image(), "create");
    fs::write(tmp.apps().join("work"), b"\x7fELFapp").unwrap();
    let before = fs::read(tmp.image()).unwrap();
    let output = pack(&tmp.image(), &tmp.apps(), &["--update"]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("directory"));
    assert_eq!(fs::read(tmp.image()).unwrap(), before);
}

#[test]
#[ignore = "subprocess tree fixture helper"]
fn image_tree_helper() {
    let image = std::env::var("TREE_TEST_IMAGE").unwrap();
    let mode = std::env::var("TREE_TEST_MODE").unwrap();
    let disk: Arc<dyn BlockDevice> = Arc::new(Image(Mutex::new(
        File::options().read(true).write(true).open(image).unwrap(),
    )));
    let filesystem = EasyFileSystem::open(disk);
    let root = EasyFileSystem::root_inode(&filesystem);
    if mode == "read" {
        let work = root.find("work").unwrap();
        let sub = work.find("sub").unwrap();
        assert!(work.is_dir() && sub.is_dir());
        assert_eq!(work.parent_id(), Ok(0));
        assert_eq!(sub.parent_id(), Ok(work.inode_id()));
        let note = sub.find("note").unwrap();
        let mut bytes = vec![0; note.size()];
        note.read_at(0, &mut bytes);
        println!(
            "TREE_IDS={},{},{};TREE_DATA={}",
            work.inode_id(),
            sub.inode_id(),
            note.inode_id(),
            String::from_utf8_lossy(&bytes)
        );
    } else {
        let work = root.mkdir_checked("work").unwrap();
        match mode.as_str() {
            "create" => {
                let sub = work.mkdir_checked("sub").unwrap();
                sub.create_checked("note")
                    .unwrap()
                    .try_write_at(0, b"student nested bytes")
                    .unwrap();
            }
            "entries" => {
                for index in 0..61 {
                    work.create_checked(&format!("n{index}")).unwrap();
                }
            }
            "bytes" => {
                let app = root.find("hello").unwrap().size();
                for index in 0..24 {
                    let size = 1024 * 1024 - if index == 23 { app } else { 0 };
                    work.create_checked(&format!("n{index}"))
                        .unwrap()
                        .try_write_at(0, &vec![0x5a; size])
                        .unwrap();
                }
            }
            "oversize" => {
                work.create_checked("large")
                    .unwrap()
                    .try_write_at(0, &vec![0x33; 1024 * 1024 + 1])
                    .unwrap();
            }
            "depth" => {
                let mut dir = work;
                for _ in 0..8 {
                    dir = dir.mkdir_checked("deep").unwrap();
                }
            }
            "depth8" => {
                let mut dir = work;
                for _ in 0..7 {
                    dir = dir.mkdir_checked("deep").unwrap();
                }
            }
            _ => panic!("unknown tree fixture"),
        }
        block_cache_sync_all();
    }
}

#[test]
fn update_refuses_invalid_inputs_layout_and_option_combinations() {
    let tmp = Scratch::new("invalid");
    let before = fs::read(tmp.image()).unwrap();
    for options in [
        &["--update", "--force"][..],
        &["--update", "--test-fixtures"][..],
    ] {
        assert!(!pack(&tmp.image(), &tmp.apps(), options).status.success());
        assert_eq!(fs::read(tmp.image()).unwrap(), before);
    }
    fs::write(tmp.apps().join("hello"), b"ordinary data").unwrap();
    assert!(!pack(&tmp.image(), &tmp.apps(), &["--update"])
        .status
        .success());
    assert_eq!(fs::read(tmp.image()).unwrap(), before);
    fs::write(tmp.apps().join("hello"), b"\x7fELFnew").unwrap();
    let mut corrupt = before;
    corrupt[4..8].copy_from_slice(&1u32.to_le_bytes());
    fs::write(tmp.image(), &corrupt).unwrap();
    assert!(!pack(&tmp.image(), &tmp.apps(), &["--update"])
        .status
        .success());
    assert_eq!(fs::read(tmp.image()).unwrap(), corrupt);
}

#[test]
fn update_refuses_directory_and_total_data_growth_without_touching_original() {
    for (mode, count) in [("entries", 62), ("data", 24)] {
        let tmp = Scratch::new(mode);
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "image_file_helper", "--nocapture"])
            .env("UPDATE_TEST_IMAGE", tmp.image())
            .env("UPDATE_TEST_NAME", "unused")
            .env("UPDATE_TEST_FILL", mode)
            .env("UPDATE_TEST_COUNT", count.to_string())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        if mode == "entries" {
            fs::write(tmp.apps().join("sum"), b"\x7fELFnew app").unwrap();
        } else {
            fs::write(tmp.apps().join("hello"), b"\x7fELFlarger app").unwrap();
        }
        let before = fs::read(tmp.image()).unwrap();
        let result = pack(&tmp.image(), &tmp.apps(), &["--update"]);
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains("would exceed"));
        assert_eq!(fs::read(tmp.image()).unwrap(), before);
    }
}

#[cfg(unix)]
#[test]
fn update_refuses_symlinks_and_leaves_target_unchanged() {
    let tmp = Scratch::new("symlink");
    let before = fs::read(tmp.image()).unwrap();
    let link = tmp.0.join("link.img");
    std::os::unix::fs::symlink(tmp.image(), &link).unwrap();
    let output = pack(&link, &tmp.apps(), &["--update"]);
    assert!(!output.status.success());
    assert_eq!(fs::read(tmp.image()).unwrap(), before);
    assert!(fs::symlink_metadata(link).unwrap().file_type().is_symlink());
}

// easy-fs has a process-global cache keyed by block ID. Fresh helper processes
// keep different images and replaced inodes from contaminating each other.
struct Image(Mutex<File>);
impl BlockDevice for Image {
    fn read_block(&self, id: usize, bytes: &mut [u8]) {
        let mut file = self.0.lock().unwrap();
        file.seek(SeekFrom::Start((id * BLOCK_SZ) as u64)).unwrap();
        file.read_exact(bytes).unwrap();
    }
    fn write_block(&self, id: usize, bytes: &[u8]) {
        let mut file = self.0.lock().unwrap();
        file.seek(SeekFrom::Start((id * BLOCK_SZ) as u64)).unwrap();
        file.write_all(bytes).unwrap();
    }
}
#[test]
#[ignore = "subprocess fixture helper; invoked by update tests"]
fn image_file_helper() {
    let image = std::env::var("UPDATE_TEST_IMAGE").unwrap();
    let name = std::env::var("UPDATE_TEST_NAME").unwrap();
    let disk: Arc<dyn BlockDevice> = Arc::new(Image(Mutex::new(
        File::options().read(true).write(true).open(image).unwrap(),
    )));
    let filesystem = EasyFileSystem::open(disk);
    let root = EasyFileSystem::root_inode(&filesystem);
    if let Ok(mode) = std::env::var("UPDATE_TEST_FILL") {
        let count: usize = std::env::var("UPDATE_TEST_COUNT").unwrap().parse().unwrap();
        let app_size = root.find("hello").unwrap().size();
        let bytes = vec![b'x'; 1024 * 1024];
        for i in 0..count {
            let inode = root.create(&format!("student{i}")).unwrap();
            if mode == "data" {
                let size = bytes.len() - if i + 1 == count { app_size } else { 0 };
                assert_eq!(inode.write_at(0, &bytes[..size]), size);
            }
        }
        block_cache_sync_all();
    } else if let Ok(data) = std::env::var("UPDATE_TEST_WRITE") {
        let inode = root
            .find(&name)
            .unwrap_or_else(|| root.create(&name).unwrap());
        inode.clear();
        assert_eq!(inode.write_at(0, data.as_bytes()), data.len());
        block_cache_sync_all();
    } else {
        let inode = root.find(&name).unwrap();
        let mut bytes = vec![0; inode.size()];
        assert_eq!(inode.read_at(0, &mut bytes), bytes.len());
        println!(
            "FILE_BYTES={}:{}",
            bytes.len(),
            String::from_utf8_lossy(&bytes)
        );
    }
}
