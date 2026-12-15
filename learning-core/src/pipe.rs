//! Byte storage shared by the two kernels. Each caller owns locking and wakeups.
pub const CAPACITY: usize = 1024;

pub struct PipeBuffer {
    bytes: [u8; CAPACITY],
    head: usize,
    len: usize,
}

impl PipeBuffer {
    pub const fn new() -> Self {
        Self {
            bytes: [0; CAPACITY],
            head: 0,
            len: 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn is_full(&self) -> bool {
        self.len == CAPACITY
    }

    pub fn write(&mut self, src: &[u8]) -> usize {
        let count = src.len().min(CAPACITY - self.len);
        let tail = (self.head + self.len) % CAPACITY;
        let first = count.min(CAPACITY - tail);
        self.bytes[tail..tail + first].copy_from_slice(&src[..first]);
        self.bytes[..count - first].copy_from_slice(&src[first..count]);
        self.len += count;
        count
    }

    /// Copy out once, even across the ring boundary. A failed copy consumes nothing.
    pub fn read_with<E>(
        &mut self,
        limit: usize,
        copy: impl FnOnce(&[u8]) -> Result<(), E>,
    ) -> Result<usize, E> {
        let count = limit.min(self.len);
        if count == 0 {
            return Ok(0);
        }
        let end = self.head + count;
        if end <= CAPACITY {
            copy(&self.bytes[self.head..end])?;
        } else {
            let first = CAPACITY - self.head;
            let mut joined = [0; CAPACITY];
            joined[..first].copy_from_slice(&self.bytes[self.head..]);
            joined[first..count].copy_from_slice(&self.bytes[..end - CAPACITY]);
            copy(&joined[..count])?;
        }
        self.head = end % CAPACITY;
        self.len -= count;
        Ok(count)
    }
}
