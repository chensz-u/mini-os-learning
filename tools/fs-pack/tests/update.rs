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
