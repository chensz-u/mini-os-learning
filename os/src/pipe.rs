//! Fixed-capacity anonymous pipes. The single hart runs kernel code with SIE=0,
//! so table changes and descriptor reference updates cannot interleave.
use crate::{
    fd::Entry,
    task::{State, Task, CURRENT, MAX_TASKS, TASKS},
};

use learning_core::pipe::{PipeBuffer, CAPACITY as PIPE_CAPACITY};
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
    buffer: PipeBuffer,
    readers: usize,
    writers: usize,
}

impl PipeSlot {
    const fn empty() -> Self {
        Self {
            used: false,
            generation: 0,
            buffer: PipeBuffer::new(),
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
    if let Some(result) = complete_read(CURRENT, key, address, length) {
        return result;
    }
    park(PendingIo::Read {
        key,
        address,
        length,
    })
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
    if let Some(result) = complete_write(key, &data[..count]) {
        return result;
    }
    park(PendingIo::Write {
        key,
        data,
        length: count,
    })
}

// Both the syscall and the scheduler use None only for "still blocked".
unsafe fn complete_read(task: usize, key: PipeKey, address: usize, length: usize) -> Option<isize> {
    let Some(pipe) = slot(key) else {
        return Some(mini_abi::EBADF);
    };
    if pipe.buffer.is_empty() && pipe.writers != 0 {
        return None;
    }
    let result = pipe.buffer.read_with(length, |bytes| {
        TASKS[task]
            .memory
            .as_mut()
            .ok_or(mini_abi::EFAULT)?
            .copy_out(address, bytes)
    });
    Some(result.map_or_else(|errno| errno, |n| n as isize))
}

unsafe fn complete_write(key: PipeKey, data: &[u8]) -> Option<isize> {
    let Some(pipe) = slot(key) else {
        return Some(mini_abi::EBADF);
    };
    if pipe.readers == 0 {
        return Some(mini_abi::EPIPE);
    }
    let written = pipe.buffer.write(data);
    (written != 0).then_some(written as isize)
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
            PendingIo::Write { key, data, length } => complete_write(key, &data[..length]),
        };
        let Some(result) = result else { continue };
        TASKS[index].pending_io = None;
        TASKS[index].ctx.x[10] = result as usize;
        TASKS[index].state = State::Ready;
        pipe_resume(index, result);
    }
}

unsafe fn park(io: PendingIo) -> isize {
    TASKS[CURRENT].pending_io = Some(io);
    TASKS[CURRENT].state = State::Waiting;
    if matches!(crate::CASE, "T31" | "T32" | "T33" | "T35") {
        let operation = match io {
            PendingIo::Read { .. } => "read",
            PendingIo::Write { .. } => "write",
        };
        crate::println!(
            "[pipe] parked pid={} operation={}",
            TASKS[CURRENT].pid,
            operation
        );
    }
    BLOCKED
}

fn pipe_resume(task: usize, result: isize) {
    if matches!(crate::CASE, "T31" | "T32" | "T33" | "T35") {
        unsafe { crate::println!("[pipe] resumed pid={} result={}", TASKS[task].pid, result) }
    }
}
