//! File syscalls for the MiniOS disk format, backed by ArceOS block devices.
use super::{TABLE, fd::Entry, memory_error, with_memory};
use crate::{memory::UserMemory, storage};
use axhal::paging::MappingFlags;
use kspin::SpinNoIrq;
use mini_abi::*;
use std::{sync::Arc, vec::Vec};

pub(crate) fn read_program(pid: usize, path: &str) -> Result<Vec<u8>, isize> {
    let table = TABLE.lock();
    let p = table
        .iter()
        .flatten()
        .find(|p| p.pid == pid)
        .ok_or(ENOSYS)?;
    storage::read_program_at(&p.live().cwd, path)
}

fn copy_in(space: &mut UserMemory, address: usize, out: &mut [u8]) -> Result<(), isize> {
    space.read_user(address, out).map_err(memory_error)
}

fn path<'a>(
    space: &mut UserMemory,
    address: usize,
    len: usize,
    bytes: &'a mut [u8; 255],
) -> Result<&'a str, isize> {
    if len == 0 {
        return Err(EINVAL);
    }
    if len > bytes.len() {
        return Err(ENAMETOOLONG);
    }
    copy_in(space, address, &mut bytes[..len])?;
    let value = core::str::from_utf8(&bytes[..len]).map_err(|_| EINVAL)?;
    storage::validate_path(value)?;
    Ok(value)
}

pub(super) fn file_io(
    pid: usize,
    op: usize,
    address: usize,
    size: usize,
    handle: &SpinNoIrq<storage::OpenFile>,
) -> Result<isize, isize> {
    with_memory(pid, |space| {
        let mut file = handle.lock();
        let flags = if op == READ {
            if !file.readable() {
                return Err(EBADF);
            }
            MappingFlags::WRITE
        } else {
            if !file.writable() {
                return Err(EBADF);
            }
            MappingFlags::READ
        };
        if !space.can_access(address, size, MappingFlags::USER | flags) {
            return Err(EFAULT);
        }
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(size).map_err(|_| ENOMEM)?;
        bytes.resize(size, 0);
        let n = if op == READ {
            file.read_with(&mut bytes, |data| {
                space.write_user(address.into(), data).map_err(memory_error)
            })?
        } else {
            space.read_user(address, &mut bytes).map_err(memory_error)?;
            file.write(&bytes)?
        };
        Ok(n as isize)
    })
}

pub(super) fn dispatch(pid: usize, op: usize, [a, b, c]: [usize; 3]) -> Result<isize, isize> {
    let mut table = TABLE.lock();
    let index = table
        .iter()
        .position(|p| p.as_ref().is_some_and(|p| p.pid == pid))
        .ok_or(ENOSYS)?;
    let p = table[index].as_mut().unwrap().live_mut();
    let cwd = p.cwd.clone();
    let mut bytes = [0; 255];
    match op {
        OPEN | MKDIR | RMDIR | UNLINK | CHDIR => {
            if op != OPEN && c != 0 {
                return Err(EINVAL);
            }
            let name = path(&mut p.space, a, b, &mut bytes)?;
            match op {
                OPEN => {
                    let slot = (3..p.files.len())
                        .find(|&i| p.files[i].is_none())
                        .ok_or(EMFILE)?;
                    // Reserve the descriptor before open can create or truncate the inode.
                    let mut handle = Arc::<SpinNoIrq<storage::OpenFile>>::try_new_uninit()
                        .map_err(|_| ENOMEM)?;
                    let file = storage::open_at(&cwd, name, c)?;
                    Arc::get_mut(&mut handle)
                        .unwrap()
                        .write(SpinNoIrq::new(file));
                    // The only reference now contains a fully initialized OpenFile.
                    p.files[slot] = Some(Entry::File(unsafe { handle.assume_init() }));
                    return Ok(slot as isize);
                }
                CHDIR => {
                    p.cwd = storage::resolve_dir(&cwd, name)?;
                }
                MKDIR => storage::mkdir_at(&cwd, name)?,
                UNLINK => storage::unlink_at(&cwd, name)?,
                _ => storage::rmdir_at(&cwd, name, |inode| {
                    table
                        .iter()
                        .flatten()
                        .filter_map(|proc| proc.resources.as_ref())
                        .any(|live| live.cwd.inode_id() == inode)
                })?,
            }
            Ok(0)
        }
        FSYNC => {
            let Some(Entry::File(file)) = p.files.get(a).and_then(Option::as_ref) else {
                return Err(EBADF);
            };
            let pages = file.lock().mapped_pages();
            if let Some(pages) = pages {
                let result = pages.writeback();
                // A later page may fail after earlier pages became clean.
                // Restore write tracking in every alias before returning.
                super::mapping::rearm(&mut *table);
                result?;
            }
            // Even a clean file must retry a previously failed barrier.
            crate::disk::sync()?;
            Ok(0)
        }
        FSTAT => {
            if c != size_of::<FileStat>() {
                return Err(EINVAL);
            }
            let Some(Entry::File(file)) = p.files.get(a).and_then(Option::as_ref) else {
                return Err(EBADF);
            };
            let stat = file.lock().stat()?;
            // All four fields are initialized u64s with no padding on RV64.
            const {
                assert!(size_of::<FileStat>() == 32);
            }
            let raw = unsafe { core::slice::from_raw_parts(core::ptr::addr_of!(stat).cast(), 32) };
            p.space.write_user(b.into(), raw).map_err(memory_error)?;
            Ok(0)
        }
        GETCWD => {
            if c != 0 {
                return Err(EINVAL);
            }
            let n = storage::cwd_path(&cwd, &mut bytes)?;
            if n > b {
                return Err(ERANGE);
            }
            p.space
                .write_user(a.into(), &bytes[..n])
                .map_err(memory_error)?;
            Ok(n as isize)
        }
        READDIRAT => {
            if b != 48 || c != 1 {
                return Err(EINVAL);
            }
            let mut request = [0u8; 48];
            copy_in(&mut p.space, a, &mut request)?;
            let mut fields = [0usize; 6];
            for (field, raw) in fields.iter_mut().zip(request.chunks_exact(8)) {
                *field = usize::from_le_bytes(raw.try_into().unwrap());
            }
            let [ptr, len, start, dest, capacity, reserved] = fields;
            if capacity > 64 || reserved != 0 {
                return Err(EINVAL);
            }
            let name = path(&mut p.space, ptr, len, &mut bytes)?;
            let mut entries = [DirEntryInfo::default(); 64];
            p.space
                .prepare_write(dest, capacity * 48)
                .map_err(memory_error)?;
            let n = storage::directory_at(&cwd, name, start, &mut entries[..capacity])?;
            // repr(C): [u8;32], u64, u64, with no padding, on little-endian RV64.
            const {
                assert!(size_of::<DirEntryInfo>() == 48);
            }
            let raw = unsafe { core::slice::from_raw_parts(entries.as_ptr().cast(), n * 48) };
            p.space.write_user(dest.into(), raw).map_err(memory_error)?;
            Ok(n as isize)
        }
        READDIR => {
            if c > 64 {
                return Err(EINVAL);
            }
            let mut entries = [FileInfo::default(); 64];
            p.space.prepare_write(b, c * 40).map_err(memory_error)?;
            let n = storage::directory(a, &mut entries[..c])?;
            // repr(C): [u8;32] followed by one RV64 usize. All bytes initialized.
            const {
                assert!(size_of::<FileInfo>() == 40);
            }
            let raw = unsafe { core::slice::from_raw_parts(entries.as_ptr().cast(), n * 40) };
            p.space.write_user(b.into(), raw).map_err(memory_error)?;
            Ok(n as isize)
        }
        STATFS => {
            if b != 112 || c != 1 {
                return Err(EINVAL);
            }
            p.space.prepare_write(a, b).map_err(memory_error)?;
            let count = table
                .iter()
                .flatten()
                .filter_map(|p| p.resources.as_ref())
                .flat_map(|p| &p.files)
                .filter(|entry| matches!(entry, Some(Entry::File(_))))
                .count();
            let info = storage::statfs(count)?;
            // V1 is fourteen contiguous initialized u64 fields.
            const {
                assert!(size_of::<FsInfo>() == 112);
            }
            let raw = unsafe { core::slice::from_raw_parts(core::ptr::addr_of!(info).cast(), 112) };
            table[index]
                .as_mut()
                .unwrap()
                .live_mut()
                .space
                .write_user(a.into(), raw)
                .map_err(memory_error)?;
            Ok(0)
        }
        _ => Err(ENOSYS),
    }
}
