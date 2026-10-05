//! Fixed-capacity anonymous pipes. The single hart runs kernel code with SIE=0,
//! so table changes and descriptor reference updates cannot interleave.
use crate::{
    fd::Entry,
    task::{State, Task, CURRENT, MAX_TASKS, TASKS},
};

pub const PIPE_CAPACITY: usize = 1024;
const PIPE_COUNT: usize = 6;
pub const BLOCKED: isize = isize::MIN;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PipeKey {
    slot: u8,
    generation: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Read,
    Write,
}

pub struct PipeEnd {
    key: PipeKey,
    direction: Direction,
}

impl PipeEnd {
    pub fn key(&self) -> PipeKey {
        self.key
    }

    pub fn direction(&self) -> Direction {
        self.direction
    }
}

impl Clone for PipeEnd {
    fn clone(&self) -> Self {
        unsafe { add_reference(self.key, self.direction) };
        Self {
            key: self.key,
            direction: self.direction,
        }
    }
}

impl Drop for PipeEnd {
    fn drop(&mut self) {
        unsafe { remove_reference(self.key, self.direction) };
    }
}

#[derive(Clone, Copy)]
pub enum PendingIo {
    Read {
        key: PipeKey,
        address: usize,
        length: usize,
    },
    Write {
        key: PipeKey,
        data: [u8; PIPE_CAPACITY],
        length: usize,
    },
}

struct PipeSlot {
    used: bool,
    generation: u32,
    bytes: [u8; PIPE_CAPACITY],
    head: usize,
    length: usize,
    readers: usize,
    writers: usize,
}

impl PipeSlot {
    const fn empty() -> Self {
        Self {
            used: false,
            generation: 0,
            bytes: [0; PIPE_CAPACITY],
            head: 0,
            length: 0,
            readers: 0,
            writers: 0,
        }
    }

    fn activate(generation: u32) -> Self {
        Self {
            used: true,
            generation,
            readers: 1,
            writers: 1,
            ..Self::empty()
        }
    }
}

static mut PIPES: [PipeSlot; PIPE_COUNT] = [const { PipeSlot::empty() }; PIPE_COUNT];
#[cfg(pipe_probe)]
static mut PUBLISH_OWNER: usize = 0;

pub unsafe fn create() -> Result<(PipeEnd, PipeEnd), isize> {
    let Some(index) = (0..PIPE_COUNT).find(|&index| !PIPES[index].used) else {
        return Err(mini_abi::ENFILE);
    };
    let generation = PIPES[index].generation.wrapping_add(1).max(1);
    PIPES[index] = PipeSlot::activate(generation);
    let key = PipeKey {
        slot: index as u8,
        generation,
    };
    Ok((
        PipeEnd {
            key,
            direction: Direction::Read,
        },
        PipeEnd {
            key,
            direction: Direction::Write,
        },
    ))
}

#[cfg(pipe_probe)]
pub unsafe fn test_control(operation: usize) -> isize {
    match operation {
        1 if PUBLISH_OWNER == 0 => {
            PUBLISH_OWNER = TASKS[CURRENT].pid;
            0
        }
        1 => mini_abi::EINVAL,
        2 => active_count() as isize,
        _ => mini_abi::EINVAL,
    }
}

#[cfg(pipe_probe)]
pub unsafe fn fail_publish_current() -> bool {
    if PUBLISH_OWNER == TASKS[CURRENT].pid {
        PUBLISH_OWNER = 0;
        true
    } else {
        false
    }
}

#[cfg(pipe_probe)]
pub unsafe fn cancel_test_owner(pid: usize) {
    if PUBLISH_OWNER == pid {
        PUBLISH_OWNER = 0;
    }
}

#[cfg(pipe_probe)]
pub unsafe fn active_count() -> usize {
    let mut count = 0;
    let base = core::ptr::addr_of!(PIPES).cast::<PipeSlot>();
    for index in 0..PIPE_COUNT {
        if (*base.add(index)).used {
            count += 1;
        }
    }
    count
}

unsafe fn slot(key: PipeKey) -> Option<&'static mut PipeSlot> {
    if key.slot as usize >= PIPE_COUNT {
        return None;
    }
    let pointer = core::ptr::addr_of_mut!(PIPES)
        .cast::<PipeSlot>()
        .add(key.slot as usize);
    let slot = &mut *pointer;
    (slot.used && slot.generation == key.generation).then_some(slot)
}

unsafe fn add_reference(key: PipeKey, direction: Direction) {
    let Some(pipe) = slot(key) else {
        panic!("stale pipe descriptor clone")
    };
    match direction {
        Direction::Read => pipe.readers += 1,
        Direction::Write => pipe.writers += 1,
    }
}

unsafe fn remove_reference(key: PipeKey, direction: Direction) {
    let Some(pipe) = slot(key) else { return };
    match direction {
        Direction::Read => {
            assert!(pipe.readers > 0);
            pipe.readers -= 1;
        }
        Direction::Write => {
            assert!(pipe.writers > 0);
            pipe.writers -= 1;
        }
    }
    if pipe.readers == 0 && pipe.writers == 0 {
        let generation = pipe.generation;
        PIPES[key.slot as usize] = PipeSlot {
            generation,
            ..PipeSlot::empty()
        };
    }
}

fn fd_slot(task: &Task, fd: usize, direction: Direction) -> Result<PipeKey, isize> {
    let Some(Some(Entry::Pipe(end))) = task.files.get(fd) else {
        return Err(mini_abi::EBADF);
    };
    if end.direction() != direction {
        return Err(mini_abi::EBADF);
    }
    Ok(end.key())
}

pub unsafe fn read_current(fd: usize, address: usize, length: usize) -> isize {
    let key = match fd_slot(&TASKS[CURRENT], fd, Direction::Read) {
        Ok(key) => key,
        Err(error) => return error,
    };
    if length == 0 {
        return 0;
    }
    let Some((available, _, writers)) = state(key) else {
        return mini_abi::EBADF;
    };
    if available == 0 {
        if writers == 0 {
            return 0;
        }
        TASKS[CURRENT].pending_io = Some(PendingIo::Read {
            key,
            address,
            length,
        });
        TASKS[CURRENT].state = State::Waiting;
        pipe_park(CURRENT, "read");
        return BLOCKED;
    }
    complete_read(CURRENT, key, address, length).unwrap_or(mini_abi::EFAULT)
}

pub unsafe fn write_current(fd: usize, address: usize, length: usize) -> isize {
    let key = match fd_slot(&TASKS[CURRENT], fd, Direction::Write) {
        Ok(key) => key,
        Err(error) => return error,
    };
    if length == 0 {
        return 0;
    }
    let count = core::cmp::min(length, PIPE_CAPACITY);
    let mut data = [0u8; PIPE_CAPACITY];
    let Some(memory) = TASKS[CURRENT].memory.as_mut() else {
        return mini_abi::ENOSYS;
    };
    if !memory.valid(address, length, false) {
        return mini_abi::EFAULT;
    }
    if let Err(error) = memory.copy_in_into(address, &mut data[..count]) {
        return error;
    }
    let Some((length, readers, _)) = state(key) else {
        return mini_abi::EBADF;
    };
    if readers == 0 {
        return mini_abi::EPIPE;
    }
    let available = PIPE_CAPACITY - length;
    if available == 0 {
        TASKS[CURRENT].pending_io = Some(PendingIo::Write {
            key,
            data,
            length: count,
        });
        TASKS[CURRENT].state = State::Waiting;
        pipe_park(CURRENT, "write");
        return BLOCKED;
    }
    write_bytes(key, &data[..core::cmp::min(count, available)])
        .map_or(mini_abi::EBADF, |n| n as isize)
}

fn state(key: PipeKey) -> Option<(usize, usize, usize)> {
    unsafe {
        let pipe = slot(key)?;
        Some((pipe.length, pipe.readers, pipe.writers))
    }
}

fn peek(key: PipeKey, out: &mut [u8]) -> Option<usize> {
    unsafe {
        let pipe = slot(key)?;
        let count = core::cmp::min(out.len(), pipe.length);
        for (index, byte) in out[..count].iter_mut().enumerate() {
            *byte = pipe.bytes[(pipe.head + index) % PIPE_CAPACITY];
        }
        Some(count)
    }
}

fn consume(key: PipeKey, count: usize) -> bool {
    unsafe {
        let Some(pipe) = slot(key) else { return false };
        if count > pipe.length {
            return false;
        }
        pipe.head = (pipe.head + count) % PIPE_CAPACITY;
        pipe.length -= count;
        true
    }
}

fn write_bytes(key: PipeKey, bytes: &[u8]) -> Option<usize> {
    unsafe {
        let pipe = slot(key)?;
        let count = core::cmp::min(bytes.len(), PIPE_CAPACITY - pipe.length);
        for (index, byte) in bytes[..count].iter().enumerate() {
            pipe.bytes[(pipe.head + pipe.length + index) % PIPE_CAPACITY] = *byte;
        }
        pipe.length += count;
        Some(count)
    }
}

fn complete_read(task: usize, key: PipeKey, address: usize, length: usize) -> Option<isize> {
    let (available, _, writers) = state(key)?;
    if available == 0 {
        return (writers == 0).then_some(0);
    }
    let mut bytes = [0u8; PIPE_CAPACITY];
    let count = peek(key, &mut bytes[..core::cmp::min(length, PIPE_CAPACITY)])?;
    let memory = unsafe { TASKS[task].memory.as_mut()? };
    if let Err(error) = memory.copy_out(address, &bytes[..count]) {
        return Some(error);
    }
    if !consume(key, count) {
        return Some(mini_abi::EBADF);
    }
    Some(count as isize)
}

unsafe fn complete_write(key: PipeKey, data: &[u8], length: usize) -> Option<isize> {
    let (queued, readers, _) = state(key)?;
    if readers == 0 {
        return Some(mini_abi::EPIPE);
    }
    let available = PIPE_CAPACITY - queued;
    if available == 0 {
        return None;
    }
    Some(write_bytes(key, &data[..core::cmp::min(length, available)])? as isize)
}

pub unsafe fn complete_waiters() {
    for index in 0..MAX_TASKS {
        if TASKS[index].state != State::Waiting {
            continue;
        }
        let Some(pending) = TASKS[index].pending_io else {
            continue;
        };
        let result = match pending {
            PendingIo::Read {
                key,
                address,
                length,
            } => complete_read(index, key, address, length),
            PendingIo::Write { key, data, length } => complete_write(key, &data, length),
        };
        let Some(result) = result else { continue };
        TASKS[index].pending_io = None;
        TASKS[index].ctx.x[10] = result as usize;
        TASKS[index].state = State::Ready;
        pipe_resume(index, result);
    }
}

fn pipe_park(task: usize, operation: &str) {
    if matches!(crate::CASE, "T31" | "T32" | "T33" | "T35") {
        unsafe {
            crate::println!(
                "[pipe] parked pid={} operation={}",
                TASKS[task].pid,
                operation
            )
        }
    }
}

fn pipe_resume(task: usize, result: isize) {
    if matches!(crate::CASE, "T31" | "T32" | "T33" | "T35") {
        unsafe { crate::println!("[pipe] resumed pid={} result={}", TASKS[task].pid, result) }
    }
}
