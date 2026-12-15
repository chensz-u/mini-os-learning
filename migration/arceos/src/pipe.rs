//! Bounded byte streams. Descriptors share endpoint ownership across fork and dup2.
use crate::process;
use axhal::paging::MappingFlags;
use core::sync::atomic::{AtomicUsize, Ordering};
use kspin::SpinNoIrq;
use learning_core::pipe::{CAPACITY, PipeBuffer};
use std::sync::Arc;

const PIPE_LIMIT: usize = 6;
static ACTIVE: AtomicUsize = AtomicUsize::new(0);

#[cfg(feature = "disk-io-audit")]
pub fn active() -> isize {
    ACTIVE.load(Ordering::Relaxed) as isize
}

struct State {
    buffer: PipeBuffer,
    reader: bool,
    writer: bool,
}

impl State {
    fn can_read(&self) -> bool {
        !self.buffer.is_empty() || !self.writer
    }
}

struct Pipe {
    state: SpinNoIrq<State>,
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
            self.pipe.state.lock().reader = false;
            self.pipe.writable.notify_all(false);
        } else {
            self.pipe.state.lock().writer = false;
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
        state: SpinNoIrq::new(State {
            buffer: PipeBuffer::new(),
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
                let mut state = pipe.state.lock();
                if size != 0 && !state.can_read() {
                    return Ok(None);
                }
                state
                    .buffer
                    .read_with(size, |bytes| {
                        space
                            .write_user(address.into(), bytes)
                            .map_err(process::memory_error)
                    })
                    .map(Some)
            });
            match result {
                Err(errno) => return errno,
                Ok(Some(count)) => {
                    if count != 0 {
                        pipe.writable.notify_all(false);
                    }
                    return count as isize;
                }
                Ok(None) => process::wait_io(pid, &pipe.readable, || pipe.state.lock().can_read()),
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
                .read_user(address, &mut bytes[..count])
                .map_err(process::memory_error)
        }) {
            return errno;
        }
        if count == 0 {
            return 0;
        }
        let pipe = &self.pipe;
        loop {
            let written = {
                let mut state = pipe.state.lock();
                if !state.reader {
                    return mini_abi::EPIPE;
                }
                state.buffer.write(&bytes[..count])
            };
            if written > 0 {
                pipe.readable.notify_all(false);
                return written as isize;
            }
            process::wait_io(pid, &pipe.writable, || {
                let state = pipe.state.lock();
                !state.buffer.is_full() || !state.reader
            });
        }
    }
}
