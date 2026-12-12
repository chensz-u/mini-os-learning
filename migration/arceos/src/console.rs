//! User console I/O over the ArceOS platform console.
use crate::process;
#[cfg(not(feature = "user-shell"))]
use axhal::console::read_bytes;
use axhal::paging::MappingFlags;
use kspin::SpinNoIrq;
#[cfg(feature = "user-shell")]
use uart::read_bytes;

#[cfg(feature = "user-shell")]
mod uart;
#[cfg(feature = "user-shell")]
static READABLE: axtask::WaitQueue = axtask::WaitQueue::new();

#[cfg(feature = "user-shell")]
pub fn init() {
    uart::init();
}

#[cfg(feature = "disk-io-audit")]
pub fn irq_count() -> usize {
    uart::count()
}

#[cfg(feature = "user-shell")]
pub fn read_wait(pid: usize, address: usize, size: usize) -> isize {
    loop {
        let result = read(pid, address, size);
        if result != 0 || size == 0 {
            return result;
        }
        process::wait_io(pid, &READABLE, uart::ready);
    }
}

const CHUNK: usize = 256;
pub(crate) const MAX_IO: usize = 65536;

struct Input {
    bytes: [u8; CHUNK],
    start: usize,
    end: usize,
}
static INPUT: SpinNoIrq<Input> = SpinNoIrq::new(Input {
    bytes: [0; CHUNK],
    start: 0,
    end: 0,
});

pub fn read(pid: usize, address: usize, size: usize) -> isize {
    let result = process::with_memory(pid, |space| {
        if !space.can_access(address, size, MappingFlags::USER | MappingFlags::WRITE) {
            return Err(mini_abi::EFAULT);
        }
        if size == 0 {
            return Ok(0);
        }
        let mut input = INPUT.lock();
        if input.start == input.end {
            input.start = 0;
            input.end = read_bytes(&mut input.bytes);
        }
        let count = size.min(input.end - input.start);
        if count != 0 {
            space
                .write_user(
                    address.into(),
                    &input.bytes[input.start..input.start + count],
                )
                .map_err(process::memory_error)?;
            input.start += count;
        }
        Ok(count as isize)
    })
    .unwrap_or_else(|errno| errno);
    #[cfg(feature = "user-shell")]
    if result > 0 {
        let buffered = {
            let input = INPUT.lock();
            input.start < input.end
        };
        if buffered {
            READABLE.notify_all(false);
        }
    }
    result
}

pub fn write(pid: usize, address: usize, size: usize) -> isize {
    if let Err(errno) = process::with_memory(pid, |space| {
        // A later lazy file page can fail. Resolve it before emitting the first chunk.
        space
            .prepare_read(address, size)
            .map_err(process::memory_error)
    }) {
        return errno;
    }
    let mut bytes = [0u8; CHUNK];
    let mut offset = 0;
    while offset < size {
        let count = CHUNK.min(size - offset);
        if let Err(e) = process::read_user(pid, address + offset, &mut bytes[..count]) {
            return e;
        }
        axhal::console::write_bytes(&bytes[..count]);
        offset += count;
    }
    size as isize
}
