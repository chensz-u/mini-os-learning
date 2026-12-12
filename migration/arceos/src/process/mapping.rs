//! Private mapping ABI. Pin the file once, never keep a descriptor lock across a fault.
#[cfg(feature = "disk-shell")]
use super::fd;
use super::{Process, TABLE};
use axhal::context::TrapFrame;

fn mapping_write(prot: usize) -> Result<bool, isize> {
    match prot {
        mini_abi::PROT_READ => Ok(false),
        p if p == (mini_abi::PROT_READ | mini_abi::PROT_WRITE) => Ok(true),
        _ => Err(mini_abi::EINVAL),
    }
}

fn mmap(p: &mut Process, frame: &TrapFrame) -> Result<usize, isize> {
    use crate::memory::Backing;
    use mini_abi::{EBADF, EINVAL, MAP_ANONYMOUS, MAP_PRIVATE};
    let r = &frame.regs;
    let writable = mapping_write(r.a2)?;
    if r.a0 != 0 {
        return Err(EINVAL);
    }
    let backing = if r.a3 == (MAP_PRIVATE | MAP_ANONYMOUS) {
        if r.a4 != usize::MAX || r.a5 != 0 {
            return Err(EINVAL);
        }
        Backing::Anonymous
    } else if r.a3 == MAP_PRIVATE {
        #[cfg(feature = "disk-shell")]
        {
            let Some(fd::Entry::File(file)) = p.files.get(r.a4).and_then(Option::as_ref) else {
                return Err(EBADF);
            };
            Backing::File(file.lock().mapping()?)
        }
        #[cfg(not(feature = "disk-shell"))]
        return Err(EBADF);
    } else {
        return Err(EINVAL);
    };
    p.space.map_private(r.a1, writable, backing, r.a5)
}

pub(super) fn dispatch(pid: usize, frame: &TrapFrame, number: usize) -> Result<isize, isize> {
    let mut table = TABLE.lock();
    let p = table.iter_mut().flatten().find(|p| p.pid == pid).unwrap();
    let r = &frame.regs;
    match number {
        mini_abi::MMAP => return mmap(p, frame).map(|addr| addr as isize),
        mini_abi::MINCORE => p.space.mincore(r.a0, r.a1, r.a2)?,
        mini_abi::MADVISE if r.a2 == mini_abi::MADV_DONTNEED => p.space.discard(r.a0, r.a1)?,
        mini_abi::MPROTECT => p.space.protect(r.a0, r.a1, mapping_write(r.a2)?)?,
        mini_abi::MUNMAP => {
            p.space.unmap(r.a0, r.a1)?;
            #[cfg(feature = "disk-shell")]
            {
                crate::storage::prune();
                crate::storage::check_close()?;
            }
        }
        _ => return Err(mini_abi::EINVAL),
    }
    Ok(0)
}
