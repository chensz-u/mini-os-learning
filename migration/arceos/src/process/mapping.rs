//! File and anonymous mapping ABI. Pin the file once, never keep a descriptor lock across a fault.
#[cfg(feature = "disk-shell")]
use super::fd;
use super::{Resources, TABLE};
use axhal::context::TrapFrame;

fn mapping_write(prot: usize) -> Result<bool, isize> {
    match prot {
        mini_abi::PROT_READ => Ok(false),
        p if p == (mini_abi::PROT_READ | mini_abi::PROT_WRITE) => Ok(true),
        _ => Err(mini_abi::EINVAL),
    }
}

fn mmap(p: &mut Resources, frame: &TrapFrame) -> Result<usize, isize> {
    use crate::memory::Backing;
    use mini_abi::{EBADF, EINVAL, MAP_ANONYMOUS, MAP_PRIVATE};
    let r = &frame.regs;
    let writable = mapping_write(r.a2)?;
    if r.a0 != 0 {
        return Err(EINVAL);
    }
    let backing = if r.a3 == (MAP_PRIVATE | MAP_ANONYMOUS)
        || r.a3 == (mini_abi::MAP_SHARED | MAP_ANONYMOUS)
    {
        if r.a4 != usize::MAX || r.a5 != 0 {
            return Err(EINVAL);
        }
        if r.a3 & mini_abi::MAP_SHARED != 0 {
            return p.space.map_shared_anon(r.a1, writable);
        }
        Backing::Anonymous
    } else if r.a3 == MAP_PRIVATE || r.a3 == mini_abi::MAP_SHARED {
        #[cfg(feature = "disk-shell")]
        {
            let Some(fd::Entry::File(file)) = p.files.get(r.a4).and_then(Option::as_ref) else {
                return Err(EBADF);
            };
            let pin = file.lock().mapping()?;
            if r.a3 == mini_abi::MAP_SHARED {
                Backing::shared(pin, writable)?
            } else {
                Backing::File(pin)
            }
        }
        #[cfg(not(feature = "disk-shell"))]
        return Err(EBADF);
    } else {
        return Err(EINVAL);
    };
    p.space.map_region(r.a1, writable, backing, r.a5)
}

#[cfg(feature = "disk-shell")]
pub(super) fn rearm(table: &mut [Option<super::Process>]) {
    for p in table
        .iter_mut()
        .flatten()
        .filter_map(|p| p.resources.as_mut())
    {
        p.space.rearm_clean();
    }
}

pub(super) fn dispatch(pid: usize, frame: &TrapFrame, number: usize) -> Result<isize, isize> {
    let mut table = TABLE.lock();
    let p = table
        .iter_mut()
        .flatten()
        .find(|p| p.pid == pid)
        .unwrap()
        .live_mut();
    let r = &frame.regs;
    match number {
        mini_abi::MMAP => return mmap(p, frame).map(|addr| addr as isize),
        mini_abi::MINCORE => p.space.mincore(r.a0, r.a1, r.a2)?,
        #[cfg(feature = "disk-shell")]
        mini_abi::MSYNC if r.a2 == mini_abi::MS_SYNC => {
            let result = p.space.sync_mapped(r.a0, r.a1);
            rearm(&mut *table);
            result?;
        }
        mini_abi::MADVISE if r.a2 == mini_abi::MADV_DONTNEED => {
            let result = p.space.discard(r.a0, r.a1);
            #[cfg(feature = "disk-shell")]
            rearm(&mut *table);
            result?;
        }
        mini_abi::MPROTECT => p.space.protect(r.a0, r.a1, mapping_write(r.a2)?)?,
        mini_abi::MUNMAP => {
            #[cfg(not(feature = "disk-shell"))]
            let result = p.space.unmap(r.a0, r.a1);
            #[cfg(feature = "disk-shell")]
            let result = crate::storage::release_mappings(|| {
                p.space.unmap(r.a0, r.a1)?;
                crate::storage::prune();
                Ok(())
            });
            #[cfg(feature = "disk-shell")]
            rearm(&mut *table);
            // A final inode reclamation error can follow a committed unmap.
            super::word::after_detach();
            result?;
        }
        _ => return Err(mini_abi::EINVAL),
    }
    Ok(0)
}
