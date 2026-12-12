//! Bounded byte streams. Descriptors share endpoint ownership across fork and dup2.
use crate::process;
use axhal::paging::MappingFlags;
use core::sync::atomic::{AtomicUsize, Ordering};
use kspin::SpinNoIrq;
use std::sync::Arc;

const CAPACITY: usize = 1024;
const PIPE_LIMIT: usize = 6;
static ACTIVE: AtomicUsize = AtomicUsize::new(0);

#[cfg(feature = "disk-io-audit")]
pub fn active() -> isize {
    ACTIVE.load(Ordering::Relaxed) as isize
}

struct Ring {
    bytes: [u8; CAPACITY],
    head: usize,
    len: usize,
    reader: bool,
    writer: bool,
}

struct Pipe {
    ring: SpinNoIrq<Ring>,
    readable: axtask::WaitQueue,
    writable: axtask::WaitQueue,
}

impl Drop for Pipe {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, Ordering::Relaxed);
    }
}

pub struct Endpoint {
    pipe: Arc<Pipe>,
    read: bool,
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        if self.read {
            self.pipe.ring.lock().reader = false;
            self.pipe.writable.notify_all(false);
        } else {
            self.pipe.ring.lock().writer = false;
            self.pipe.readable.notify_all(false);
        }
    }
}

pub fn pair() -> Result<(Arc<Endpoint>, Arc<Endpoint>), isize> {
    ACTIVE
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
            (n < PIPE_LIMIT).then_some(n + 1)
        })
        .map_err(|_| mini_abi::ENFILE)?;
    // If Arc allocation fails it drops the supplied Pipe, returning its quota.
    let pipe = Arc::try_new(Pipe {
        ring: SpinNoIrq::new(Ring {
            bytes: [0; CAPACITY],
            head: 0,
            len: 0,
            reader: true,
            writer: true,
        }),
        readable: axtask::WaitQueue::new(),
        writable: axtask::WaitQueue::new(),
    })
    .map_err(|_| mini_abi::ENOMEM)?;
    let read = Arc::try_new(Endpoint {
        pipe: pipe.clone(),
        read: true,
    })
    .map_err(|_| mini_abi::ENOMEM)?;
    let write = Arc::try_new(Endpoint { pipe, read: false }).map_err(|_| mini_abi::ENOMEM)?;
    Ok((read, write))
}

impl Endpoint {
    pub fn read(&self, pid: usize, address: usize, size: usize) -> isize {
        if !self.read {
            return mini_abi::EBADF;
        }
        let pipe = &self.pipe;
        loop {
            let result = process::with_memory(pid, |space| {
                if !space.can_access(address, size, MappingFlags::USER | MappingFlags::WRITE) {
                    return Err(mini_abi::EFAULT);
                }
                let mut ring = pipe.ring.lock();
                if size == 0 || ring.len == 0 {
                    return Ok(if size == 0 || !ring.writer {
                        Some(0)
                    } else {
                        None
                    });
                }
                let count = size.min(ring.len);
                let first = count.min(CAPACITY - ring.head);
                let mut bytes = [0; CAPACITY];
                bytes[..first].copy_from_slice(&ring.bytes[ring.head..ring.head + first]);
                bytes[first..count].copy_from_slice(&ring.bytes[..count - first]);
                space
                    .write_user(address.into(), &bytes[..count])
                    .map_err(process::memory_error)?;
                ring.head = (ring.head + count) % CAPACITY;
                ring.len -= count;
                Ok(Some(count))
            });
            match result {
                Err(errno) => return errno,
                Ok(Some(count)) => {
                    if count != 0 {
                        pipe.writable.notify_all(false);
                    }
                    return count as isize;
                }
                Ok(None) => process::wait_io(pid, &pipe.readable, || {
                    let ring = pipe.ring.lock();
                    ring.len > 0 || !ring.writer
                }),
            }
        }
    }

    pub fn write(&self, pid: usize, address: usize, size: usize) -> isize {
        if self.read {
            return mini_abi::EBADF;
        }
        let count = size.min(CAPACITY);
        let mut bytes = [0; CAPACITY];
        if let Err(errno) = process::with_memory(pid, |space| {
            if !space.can_access(address, size, MappingFlags::USER | MappingFlags::READ) {
                return Err(mini_abi::EFAULT);
            }
            space
                .read(address.into(), &mut bytes[..count])
                .map_err(process::memory_error)
        }) {
            return errno;
        }
        if count == 0 {
            return 0;
        }
        let pipe = &self.pipe;
        loop {
            let mut ring = pipe.ring.lock();
            if !ring.reader {
                return mini_abi::EPIPE;
            }
            let written = count.min(CAPACITY - ring.len);
            if written > 0 {
                let tail = (ring.head + ring.len) % CAPACITY;
                let first = written.min(CAPACITY - tail);
                ring.bytes[tail..tail + first].copy_from_slice(&bytes[..first]);
                ring.bytes[..written - first].copy_from_slice(&bytes[first..written]);
                ring.len += written;
                drop(ring);
                pipe.readable.notify_all(false);
                return written as isize;
            }
            drop(ring);
            process::wait_io(pid, &pipe.writable, || {
                let ring = pipe.ring.lock();
                ring.len < CAPACITY || !ring.reader
            });
        }
    }
}
