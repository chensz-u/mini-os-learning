//! Create a regular-file easy-fs image explicitly; never run during normal boot.
use easy_fs::{block_cache_sync_all, BlockDevice, EasyFileSystem, BLOCK_SZ};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
mod check;
mod update;

const BLOCKS: u32 = 65536;
const FILE_LIMIT: usize = 1024 * 1024;
const TOTAL_LIMIT: usize = 24 * FILE_LIMIT;
const ENTRY_LIMIT: usize = 64;

struct Image {
    file: Mutex<File>,
    home_offset: u64,
}
impl BlockDevice for Image {
    fn read_block(&self, block: usize, bytes: &mut [u8]) {
        assert!(block < BLOCKS as usize && bytes.len() == BLOCK_SZ);
        let mut file = self.file.lock().unwrap();
        file.seek(SeekFrom::Start(
            self.home_offset + (block * BLOCK_SZ) as u64,
        ))
        .expect("image seek");
        file.read_exact(bytes).expect("image read");
    }
    fn write_block(&self, block: usize, bytes: &[u8]) {
        assert!(block < BLOCKS as usize && bytes.len() == BLOCK_SZ);
        let mut file = self.file.lock().unwrap();
        file.seek(SeekFrom::Start(
            self.home_offset + (block * BLOCK_SZ) as u64,
        ))
        .expect("image seek");
        file.write_all(bytes).expect("image write");
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 27
        && name != "."
        && name != ".."
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn validate_app_bytes(name: &str, bytes: &[u8]) -> Result<(), String> {
    // Recheck the bytes actually read: metadata may predate a source change.
    if bytes.len() > FILE_LIMIT {
        return Err(format!("file size exceeds 1 MiB limit: {name}"));
    }
    if !bytes.starts_with(b"\x7fELF") {
        return Err(format!("app is not ELF: {name}"));
    }
    Ok(())
}

fn load_apps(directory: &Path, fixtures: bool) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut entries: Vec<_> = fs::read_dir(directory)
        .map_err(|e| format!("app directory: {e}"))?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    entries.sort_by_key(|e| e.file_name());
    let mut files = Vec::new();
    for entry in entries {
        if !entry.file_type().map_err(|e| e.to_string())?.is_file() {
            return Err(format!(
                "app entry must be a regular file: {}",
                entry.path().display()
            ));
        }
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| "app name must be ASCII".to_string())?;
        if !valid_name(&name)
            || name == "note.txt"
            || (fixtures && matches!(name.as_str(), "badelf" | "data.txt"))
        {
            return Err(format!("invalid or reserved app name: {name}"));
        }
        let len = entry.metadata().map_err(|e| e.to_string())?.len();
        if len > FILE_LIMIT as u64 {
            return Err(format!("file size exceeds 1 MiB limit: {name}"));
        }
        let bytes = fs::read(entry.path()).map_err(|e| e.to_string())?;
        validate_app_bytes(&name, &bytes)?;
        files.push((name, bytes));
    }
    files.push(("note.txt".into(), Vec::new()));
    if fixtures {
        files.push(("badelf".into(), b"\x7fELFtruncated".to_vec()));
        files.push((
            "data.txt".into(),
            b"ordinary data, not an executable\n".to_vec(),
        ));
    }
    if files.len() > ENTRY_LIMIT || files.iter().map(|(_, b)| b.len()).sum::<usize>() > TOTAL_LIMIT
    {
        return Err("image quota limit: 64 entries and 24 MiB aggregate file data".into());
    }
    Ok(files)
}

fn run() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let image_path = PathBuf::from(
        args.next()
            .ok_or("usage: fs-pack IMAGE APP_DIR [--force] [--test-fixtures]")?,
    );
    let app_dir = PathBuf::from(args.next().ok_or("missing app directory")?);
    if app_dir.as_os_str() == "--journal-copy" {
        let destination = args
            .next()
            .ok_or("missing destination for --journal-copy")?;
        if args.next().is_some() {
            return Err("usage: fs-pack SOURCE --journal-copy NEW_IMAGE".into());
        }
        return check::journal_copy(&image_path, Path::new(&destination));
    }
    if app_dir.as_os_str() == "--check" {
        if args.next().is_some() {
            return Err("usage: fs-pack IMAGE --check (read-only; no other options)".into());
        }
        return check::run(&image_path);
    }
    let mut force = false;
    let mut fixtures = false;
    let mut update = false;
    for option in args {
        match option.to_str() {
            Some("--force") => force = true,
            Some("--test-fixtures") => fixtures = true,
            Some("--update") => update = true,
            _ => return Err(format!("unknown option: {}", option.to_string_lossy())),
        }
    }
    if update {
        if force || fixtures {
            return Err("--update cannot be combined with --force or --test-fixtures".into());
        }
        return update::run(&image_path, &app_dir);
    }
    // Refuse all existing paths by default. --force only permits a regular file.
    match fs::symlink_metadata(&image_path) {
        Ok(metadata) => {
            if !force {
                return Err("image exists; use --force explicitly to replace it".into());
            }
            if !metadata.file_type().is_file() {
                return Err("image must be a regular file, not a device or symlink".into());
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
    }
    // Validate all input before any existing image could be truncated.
    let files = load_apps(&app_dir, fixtures)?;
    if let Some(parent) = image_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    if force {
        options.create(true).truncate(true);
    } else {
        options.create_new(true);
    }
    let file = options.open(&image_path).map_err(|e| e.to_string())?;
    file.set_len(BLOCKS as u64 * BLOCK_SZ as u64)
        .map_err(|e| e.to_string())?;
    let image = Arc::new(Image {
        file: Mutex::new(file),
        home_offset: 0,
    });
    let device: Arc<dyn BlockDevice> = image.clone();
    let filesystem = EasyFileSystem::create(device, BLOCKS, 1);
    let root = EasyFileSystem::root_inode(&filesystem);
    for (name, bytes) in &files {
        let inode = root
            .create_checked(name)
            .map_err(|e| format!("create {name}: {e:?}"))?;
        if !bytes.is_empty()
            && inode
                .try_write_at(0, bytes)
                .map_err(|e| format!("write {name}: {e:?}"))?
                != bytes.len()
        {
            return Err(format!("short write: {name}"));
        }
    }
    block_cache_sync_all();
    let mut backing = image.file.lock().unwrap();
    backing.flush().map_err(|e| e.to_string())?;
    backing.sync_all().map_err(|e| e.to_string())?;
    println!(
        "[fs-image] {}: 32 MiB, {} files",
        image_path.display(),
        files.len()
    );
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("fs-pack: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod input_tests {
    use super::*;
    #[test]
    fn validates_actual_read_buffer_including_growth_past_limit() {
        let mut bytes = vec![0; FILE_LIMIT + 1];
        bytes[..4].copy_from_slice(b"\x7fELF");
        assert!(validate_app_bytes("grown", &bytes).is_err());
        assert!(validate_app_bytes("boundary", &bytes[..FILE_LIMIT]).is_ok());
        assert!(validate_app_bytes("data", b"ordinary data").is_err());
    }
}
