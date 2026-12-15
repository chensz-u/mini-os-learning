use super::TABLE;
use crate::{console, pipe};
use std::sync::Arc;

#[derive(Clone)]
pub(super) enum Entry {
    Input,
    Output,
    Pipe(Arc<pipe::Endpoint>),
    #[cfg(feature = "disk-shell")]
    File(Arc<kspin::SpinNoIrq<crate::storage::OpenFile>>),
}

pub(super) type Table = [Option<Entry>; 16];

pub(super) fn standard() -> Table {
    let mut files = Table::default();
    files[0] = Some(Entry::Input);
    files[1] = Some(Entry::Output);
    files[2] = Some(Entry::Output);
    files
}

pub(super) fn io(pid: usize, op: usize, fd: usize, address: usize, size: usize) -> isize {
    if size > console::MAX_IO {
        return mini_abi::EINVAL;
    }
    #[cfg(feature = "user-shell")]
    let blocking = op == mini_abi::READ_WAIT;
    let op = if op == mini_abi::READ_WAIT {
        mini_abi::READ
    } else {
        op
    };
    let handle = {
        let table = TABLE.lock();
        let p = table
            .iter()
            .flatten()
            .find(|p| p.pid == pid)
            .unwrap()
            .live();
        // The original READ ABI validates the destination before the descriptor,
        // including zero-length calls whose address lies outside user space.
        if op == mini_abi::READ
            && !p.space.can_access(
                address,
                size,
                axhal::paging::MappingFlags::USER | axhal::paging::MappingFlags::WRITE,
            )
        {
            return mini_abi::EFAULT;
        }
        p.files.get(fd).cloned().flatten()
    };
    match (op, handle) {
        #[cfg(feature = "user-shell")]
        (mini_abi::READ, Some(Entry::Input)) if blocking => console::read_wait(pid, address, size),
        (mini_abi::READ, Some(Entry::Input)) => console::read(pid, address, size),
        (mini_abi::WRITE, Some(Entry::Output)) => console::write(pid, address, size),
        (mini_abi::READ, Some(Entry::Pipe(end))) => end.read(pid, address, size),
        (mini_abi::WRITE, Some(Entry::Pipe(end))) => end.write(pid, address, size),
        #[cfg(feature = "disk-shell")]
        (_, Some(Entry::File(file))) => {
            super::filesystem::file_io(pid, op, address, size, &file).unwrap_or_else(|e| e)
        }
        _ => mini_abi::EBADF,
    }
}

pub(super) fn pipe(pid: usize, address: usize) -> isize {
    let mut table = TABLE.lock();
    let p = table
        .iter_mut()
        .flatten()
        .find(|p| p.pid == pid)
        .unwrap()
        .live_mut();
    let mut free = (3..p.files.len()).filter(|&i| p.files[i].is_none());
    let (Some(a), Some(b)) = (free.next(), free.next()) else {
        return mini_abi::EMFILE;
    };
    let (read, write) = match pipe::pair() {
        Ok(ends) => ends,
        Err(errno) => return errno,
    };
    let mut bytes = [0; 16];
    bytes[..8].copy_from_slice(&a.to_le_bytes());
    bytes[8..].copy_from_slice(&b.to_le_bytes());
    if let Err(error) = p.space.write_user(address.into(), &bytes) {
        return super::memory_error(error);
    }
    p.files[a] = Some(Entry::Pipe(read));
    p.files[b] = Some(Entry::Pipe(write));
    0
}

pub(super) fn release<T>(entries: T) {
    #[cfg(feature = "disk-shell")]
    let _guard = kernel_guard::NoPreemptIrqSave::new();
    drop(entries);
    #[cfg(feature = "disk-shell")]
    crate::storage::prune();
}

pub(super) fn close(pid: usize, fd: usize) -> isize {
    let old = {
        let mut table = TABLE.lock();
        let p = table
            .iter_mut()
            .flatten()
            .find(|p| p.pid == pid)
            .unwrap()
            .live_mut();
        p.files.get_mut(fd).and_then(Option::take)
    };
    if old.is_none() {
        return mini_abi::EBADF;
    }
    #[cfg(feature = "disk-shell")]
    let file = matches!(old, Some(Entry::File(_)));
    release(old);
    #[cfg(feature = "disk-shell")]
    if file {
        return crate::storage::check_close().map_or_else(|errno| errno, |_| 0);
    }
    0
}

pub(super) fn dup2(pid: usize, source: usize, target: usize) -> isize {
    let mut table = TABLE.lock();
    let p = table
        .iter_mut()
        .flatten()
        .find(|p| p.pid == pid)
        .unwrap()
        .live_mut();
    let Some(handle) = p.files.get(source).cloned().flatten() else {
        return mini_abi::EBADF;
    };
    let Some(slot) = p.files.get_mut(target) else {
        return mini_abi::EBADF;
    };
    let old = slot.replace(handle);
    drop(table);
    release(old);
    target as isize
}
