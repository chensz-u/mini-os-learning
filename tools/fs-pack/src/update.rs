//! Offline image transaction: all mutations target a sibling copy.
use super::{load_apps, valid_name, Image, BLOCKS, ENTRY_LIMIT, FILE_LIMIT, TOTAL_LIMIT};
use easy_fs::{block_cache_sync_all, BlockDevice, EasyFileSystem, Inode, BLOCK_SZ};
use std::collections::{BTreeMap, BTreeSet};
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

// Bound both traversal work and object identity; directory bytes are physical
// metadata rather than ordinary-file logical quota.
fn tree_usage(root: &Inode) -> Result<(BTreeMap<String, usize>, usize, usize), String> {
    let mut sizes = BTreeMap::new();
    let mut bytes = 0usize;
    let mut count = 0usize;
    let mut visited = BTreeSet::from([0u32]);
    let mut pending = vec![(
        root.inode_by_id(0)
            .map_err(|e| format!("update: root: {e:?}"))?,
        0usize,
    )];
    while let Some((directory, depth)) = pending.pop() {
        let names = directory.ls();
        if names.len() > ENTRY_LIMIT {
            return Err("update: tree exceeds 64 entries".into());
        }
        let mut local = BTreeSet::new();
        for name in names {
            if !valid_name(&name) || !local.insert(name.clone()) {
                return Err("update: invalid or duplicate directory entry".into());
            }
            count += 1;
            if count > ENTRY_LIMIT {
                return Err("update: tree exceeds 64 entries".into());
            }
            let inode = directory
                .find(&name)
                .ok_or("update: missing directory inode")?;
            let id = inode.inode_id();
            directory
                .inode_by_id(id)
                .map_err(|e| format!("update: invalid inode: {e:?}"))?;
            if !visited.insert(id) {
                return Err("update: cyclic or multiply named inode".into());
            }
            if inode.is_dir() {
                if depth >= 8 {
                    return Err("update: directory depth exceeds 8".into());
                }
                if inode
                    .parent_id()
                    .map_err(|e| format!("update: parent: {e:?}"))?
                    != directory.inode_id()
                {
                    return Err("update: inconsistent directory parent".into());
                }
                pending.push((inode, depth + 1));
            } else {
                let size = inode.size();
                if size > FILE_LIMIT {
                    return Err("update: file exceeds 1 MiB".into());
                }
                bytes = bytes
                    .checked_add(size)
                    .ok_or("update: file bytes overflow")?;
                if bytes > TOTAL_LIMIT {
                    return Err("update: existing data exceeds 24 MiB".into());
                }
                if depth == 0 {
                    sizes.insert(name, size);
                }
            }
        }
    }
    Ok((sizes, bytes, count))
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
    // Validate bytes before easy-fs forms typed references to persisted inodes.
    // Scan the exact private copy subsequently updated, not a second path read.
    super::check::file(&mut copy)?;
    let image = Arc::new(Image(Mutex::new(copy)));
    let device: Arc<dyn BlockDevice> = image.clone();
    let filesystem = EasyFileSystem::open(device);
    let root = EasyFileSystem::root_inode(&filesystem);
    let (mut sizes, mut bytes_used, mut entries_used) = tree_usage(&root)?;
    // Check every replacement and the final quotas before the first mutation.
    for (name, bytes) in &files {
        if let Some(inode) = root.find(name) {
            if inode.is_dir() {
                return Err(format!("update refuses to overwrite directory: {name}"));
            }
            let mut magic = [0; 4];
            if inode.read_at(0, &mut magic) != 4 || magic != *b"\x7fELF" {
                return Err(format!("update refuses to overwrite data file: {name}"));
            }
        } else {
            entries_used += 1;
        }
        bytes_used = bytes_used - sizes.get(name).copied().unwrap_or(0) + bytes.len();
        sizes.insert(name.clone(), bytes.len());
    }
    if entries_used > ENTRY_LIMIT || bytes_used > TOTAL_LIMIT {
        return Err("update would exceed 64 entries or 24 MiB".into());
    }
    // Clear all replaced apps first: growing one must not exceed the budget
    // temporarily while another is about to shrink.
    for (name, _) in &files {
        if let Some(inode) = root.find(name) {
            inode
                .try_clear()
                .map_err(|e| format!("update: clear {name}: {e:?}"))?;
        }
    }
    for (name, bytes) in &files {
        let inode = match root.find(name) {
            Some(inode) => inode,
            None => root
                .create_checked(name)
                .map_err(|e| format!("update: create {name}: {e:?}"))?,
        };
        if inode
            .try_write_at(0, bytes)
            .map_err(|e| format!("update: write {name}: {e:?}"))?
            != bytes.len()
        {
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
