//! Offline image transaction: all mutations target a sibling copy.
use super::{load_apps, valid_name, Image, BLOCKS, ENTRY_LIMIT, FILE_LIMIT, TOTAL_LIMIT};
use easy_fs::{block_cache_sync_all, BlockDevice, EasyFileSystem, BLOCK_SZ};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

struct Temporary(PathBuf);
impl Drop for Temporary {
    fn drop(&mut self) {
        // This exact file was exclusively created by this transaction.
        let _ = fs::remove_file(&self.0);
    }
}

pub fn run(image_path: &Path, app_dir: &Path) -> Result<(), String> {
    let files: Vec<_> = load_apps(app_dir, false)?
        .into_iter()
        .filter(|(name, _)| name != "note.txt")
        .collect();
    if files.is_empty() {
        return Err("update needs at least one app".into());
    }
    let metadata = fs::symlink_metadata(image_path).map_err(|e| e.to_string())?;
    if !metadata.file_type().is_file() || metadata.len() != BLOCKS as u64 * BLOCK_SZ as u64 {
        return Err(
            "update requires an existing regular 32 MiB image, not a device or symlink".into(),
        );
    }
    let mut source = File::open(image_path).map_err(|e| e.to_string())?;
    let mut header = [0; 24];
    source.read_exact(&mut header).map_err(|e| e.to_string())?;
    let expected = [0x3b80_0001u32, BLOCKS, 1, 1024, 16, 64494];
    if !expected
        .iter()
        .enumerate()
        .all(|(i, word)| u32::from_le_bytes(header[i * 4..i * 4 + 4].try_into().unwrap()) == *word)
    {
        return Err("update: unsupported or damaged image layout".into());
    }
    source.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    let mut name = OsString::from(".");
    name.push(
        image_path
            .file_name()
            .ok_or("image must have a file name")?,
    );
    name.push(format!(".update-{}.tmp", std::process::id()));
    let temporary = image_path.with_file_name(name);
    let mut copy = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|e| format!("temporary image: {e}"))?;
    let guard = Temporary(temporary);
    std::io::copy(&mut source, &mut copy).map_err(|e| e.to_string())?;
    copy.set_permissions(metadata.permissions())
        .map_err(|e| e.to_string())?;
    let image = Arc::new(Image(Mutex::new(copy)));
    let device: Arc<dyn BlockDevice> = image.clone();
    let filesystem = EasyFileSystem::open(device);
    let root = EasyFileSystem::root_inode(&filesystem);
    let mut sizes = BTreeMap::new();
    let names = root.ls();
    if names.len() > ENTRY_LIMIT {
        return Err("update: directory exceeds 64 entries".into());
    }
    for name in &names {
        if !valid_name(name) {
            return Err("update: invalid directory entry".into());
        }
        let size = root
            .find(name)
            .ok_or("update: missing directory inode")?
            .size();
        if size > FILE_LIMIT || sizes.insert(name.clone(), size).is_some() {
            return Err("update: oversized or duplicate file".into());
        }
    }
    if sizes.values().sum::<usize>() > TOTAL_LIMIT {
        return Err("update: existing data exceeds 24 MiB".into());
    }
    // Check every replacement and the final quotas before the first mutation.
    for (name, bytes) in &files {
        if let Some(inode) = root.find(name) {
            let mut magic = [0; 4];
            if inode.read_at(0, &mut magic) != 4 || magic != *b"\x7fELF" {
                return Err(format!("update refuses to overwrite data file: {name}"));
            }
        }
        sizes.insert(name.clone(), bytes.len());
    }
    if sizes.len() > ENTRY_LIMIT || sizes.values().sum::<usize>() > TOTAL_LIMIT {
        return Err("update would exceed 64 entries or 24 MiB".into());
    }
    // Clear all replaced apps first: growing one must not exceed the budget
    // temporarily while another is about to shrink.
    for (name, _) in &files {
        if let Some(inode) = root.find(name) {
            inode.clear();
        }
    }
    for (name, bytes) in &files {
        let inode = root
            .find(name)
            .or_else(|| root.create(name))
            .ok_or_else(|| format!("update: cannot create {name}"))?;
        if inode.write_at(0, bytes) != bytes.len() {
            return Err(format!("update: short write for {name}"));
        }
    }
    block_cache_sync_all();
    {
        let mut backing = image.0.lock().unwrap();
        backing.flush().map_err(|e| e.to_string())?;
        backing.sync_all().map_err(|e| e.to_string())?;
    }
    // The wrapper holds a POSIX image lock; the CLI is an offline operation.
    // Refuse replacement if the path changed while the copy was being built.
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let now = fs::symlink_metadata(image_path).map_err(|e| e.to_string())?;
        let original = source.metadata().map_err(|e| e.to_string())?;
        if !now.file_type().is_file()
            || now.ino() != original.ino()
            || now.dev() != original.dev()
            || now.len() != metadata.len()
            || now.mtime() != metadata.mtime()
            || now.mtime_nsec() != metadata.mtime_nsec()
        {
            return Err("update: source image changed; shut down QEMU first".into());
        }
    }
    fs::rename(&guard.0, image_path).map_err(|e| e.to_string())?;
    // Best-effort directory sync: a failure after rename cannot roll it back.
    #[cfg(unix)]
    if let Ok(parent) = File::open(
        image_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    ) {
        if let Err(error) = parent.sync_all() {
            eprintln!("fs-update: replaced image; directory sync unavailable: {error}");
        }
    }
    println!(
        "[fs-update] {}: {} apps updated; other files preserved",
        image_path.display(),
        files.len()
    );
    Ok(())
}
