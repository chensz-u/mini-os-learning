use easy_fs::{BlockDevice, EasyFileSystem, BLOCK_SZ};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

struct Scratch(PathBuf);
impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mini-os-fs-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

struct Image(Mutex<File>);
impl BlockDevice for Image {
    fn read_block(&self, id: usize, bytes: &mut [u8]) {
        let mut f = self.0.lock().unwrap();
        f.seek(SeekFrom::Start((id * BLOCK_SZ) as u64)).unwrap();
        f.read_exact(bytes).unwrap();
    }
    fn write_block(&self, id: usize, bytes: &[u8]) {
        let mut f = self.0.lock().unwrap();
        f.seek(SeekFrom::Start((id * BLOCK_SZ) as u64)).unwrap();
        f.write_all(bytes).unwrap();
    }
}
fn pack(image: &Path, apps: &Path, force: bool) -> std::process::Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_fs-pack"));
    command.arg(image).arg(apps);
    if force {
        command.arg("--force");
    }
    command.output().unwrap()
}

#[test]
fn pack_persists_apps_and_refuses_existing_image_without_force() {
    let tmp = Scratch::new("persist");
    let apps = tmp.0.join("apps");
    fs::create_dir(&apps).unwrap();
    let elf = b"\x7fELFtest program bytes";
    fs::write(apps.join("hello"), elf).unwrap();
    let image = tmp.0.join("fs.img");
    let output = pack(&image, &apps, false);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(fs::metadata(&image).unwrap().len(), 32 * 1024 * 1024);

    let original = fs::read(&image).unwrap();
    fs::write(apps.join("hello"), b"\x7fELFreplacement").unwrap();
    let refused = pack(&image, &apps, false);
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("--force"));
    assert_eq!(fs::read(&image).unwrap(), original);

    let disk: Arc<dyn BlockDevice> = Arc::new(Image(Mutex::new(
        File::options().read(true).write(true).open(&image).unwrap(),
    )));
    let filesystem = EasyFileSystem::open(disk);
    let root = EasyFileSystem::root_inode(&filesystem);
    let mut bytes = [0u8; 64];
    let read = root.find("hello").unwrap().read_at(0, &mut bytes);
    assert_eq!(&bytes[..read], elf);
    assert!(root.find("note.txt").is_some());
    assert_eq!(root.find("note.txt").unwrap().read_at(0, &mut bytes), 0);

    // Force is explicit, and rebuilding is checked in a separate CLI process.
    assert!(pack(&image, &apps, true).status.success());
    assert_ne!(fs::read(&image).unwrap(), original);
}

#[test]
fn rejects_invalid_names_before_creating_an_image() {
    let tmp = Scratch::new("name");
    let apps = tmp.0.join("apps");
    fs::create_dir(&apps).unwrap();
    fs::write(apps.join("name with spaces"), b"\x7fELFbad").unwrap();
    let image = tmp.0.join("fs.img");
    let output = pack(&image, &apps, false);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("name"));
    assert!(!image.exists());
}

#[test]
fn journal_copy_is_new_checked_and_preserves_source() {
    let dir = Scratch::new("journal");
    let apps = dir.0.join("apps");
    fs::create_dir(&apps).unwrap();
    fs::write(apps.join("hello"), b"\x7fELForiginal").unwrap();
    let src = dir.0.join("original.img");
    assert!(pack(&src, &apps, false).status.success());
    let before = fs::read(&src).unwrap();
    let dst = dir.0.join("journal.img");
    let copy = |to: &Path| {
        Command::new(env!("CARGO_BIN_EXE_fs-pack"))
            .arg(&src)
            .arg("--journal-copy")
            .arg(to)
            .output()
            .unwrap()
    };
    let check = || {
        Command::new(env!("CARGO_BIN_EXE_fs-pack"))
            .arg(&dst)
            .arg("--check")
            .output()
            .unwrap()
    };
    let creation = copy(&dst);
    assert!(creation.status.success(), "{:?}", creation);
    assert!(check().status.success());
    assert!(!copy(&dst).status.success());
    assert!(!copy(&src).status.success());
    assert!(fs::read(&src).unwrap() == before);
    let mut bytes = fs::read(&dst).unwrap();
    assert!(bytes[2 * 1024 * 1024..] == before);
    bytes[512] = 1;
    fs::write(&dst, &bytes).unwrap();
    let broken = check();
    assert_eq!(broken.status.code(), Some(1));
    assert_eq!(
        String::from_utf8(broken.stderr).unwrap().trim(),
        "fs-pack: check: corrupt journal; image unchanged"
    );
    assert!(fs::read(&dst).unwrap() == bytes);
    bytes[512] = 0;
    bytes[0] ^= 1;
    fs::write(&dst, &bytes).unwrap();
    let broken = check();
    assert_eq!(broken.status.code(), Some(1));
    assert_eq!(
        String::from_utf8(broken.stderr).unwrap().trim(),
        "fs-pack: check: corrupt journal; image unchanged"
    );
    fs::write(&src, [0; 512]).unwrap();
    let invalid = dir.0.join("bad.img");
    assert!(!copy(&invalid).status.success());
    assert!(!invalid.exists());
}

#[test]
fn rejects_quota_overflow_before_creating_an_image() {
    let tmp = Scratch::new("quota");
    let apps = tmp.0.join("apps");
    fs::create_dir(&apps).unwrap();
    let mut bytes = vec![0u8; 1024 * 1024 + 1];
    bytes[..4].copy_from_slice(b"\x7fELF");
    fs::write(apps.join("too_big"), bytes).unwrap();
    let image = tmp.0.join("fs.img");
    let output = pack(&image, &apps, false);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("limit"));
    assert!(!image.exists());
}
