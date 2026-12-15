#![no_std]
#![forbid(unsafe_code)]

pub mod command;
pub mod elf;
pub mod pipe;
pub mod pipeline;

use core::ops::Range;

/// Fixed-capacity queue failures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueError {
    ZeroCapacity,
    Full,
}

/// A FIFO ring buffer backed by an inline array, with no heap allocation.
pub struct FixedQueue<const N: usize> {
    storage: [i32; N],
    head: usize,
    len: usize,
}

impl<const N: usize> FixedQueue<N> {
    pub fn new() -> Result<Self, QueueError> {
        if N == 0 {
            return Err(QueueError::ZeroCapacity);
        }
        Ok(Self {
            storage: [0; N],
            head: 0,
            len: 0,
        })
    }

    /// Inserts a value, preserving existing items if the queue is full.
    pub fn push(&mut self, value: i32) -> Result<(), QueueError> {
        if self.len == N {
            return Err(QueueError::Full);
        }
        let tail = (self.head + self.len) % N;
        self.storage[tail] = value;
        self.len += 1;
        Ok(())
    }

    pub fn pop(&mut self) -> Option<i32> {
        if self.is_empty() {
            return None;
        }
        let value = self.storage[self.head];
        self.head = (self.head + 1) % N;
        self.len -= 1;
        Some(value)
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseIntError {
    Empty,
    InvalidDigit,
    Overflow,
}

/// Parses ASCII decimal digits with an optional leading `+` or `-`.
/// Whitespace, missing digits, and non-decimal characters are rejected.
pub fn parse_i64(input: &str) -> Result<i64, ParseIntError> {
    let bytes = input.as_bytes();
    let first = *bytes.first().ok_or(ParseIntError::Empty)?;
    let (negative, digits) = match first {
        b'-' => (true, &bytes[1..]),
        b'+' => (false, &bytes[1..]),
        _ => (false, bytes),
    };
    if digits.is_empty() {
        return Err(ParseIntError::InvalidDigit);
    }

    let mut value = 0i64;
    for &byte in digits {
        if !byte.is_ascii_digit() {
            return Err(ParseIntError::InvalidDigit);
        }
        let digit = i64::from(byte - b'0');
        value = value.checked_mul(10).ok_or(ParseIntError::Overflow)?;
        // Accumulating negative values directly permits i64::MIN.
        value = if negative {
            value.checked_sub(digit)
        } else {
            value.checked_add(digit)
        }
        .ok_or(ParseIntError::Overflow)?;
    }
    Ok(value)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeError {
    InvalidBounds,
    AddressOverflow,
    OutOfBounds,
}

/// Validates `[start, start + len)` inside the allowed region `[low, high)`.
/// For `len == 0`, `start == high` is valid; this function dereferences nothing.
pub fn checked_user_range(
    start: usize,
    len: usize,
    low: usize,
    high: usize,
) -> Result<Range<usize>, RangeError> {
    if low > high {
        return Err(RangeError::InvalidBounds);
    }
    let end = start.checked_add(len).ok_or(RangeError::AddressOverflow)?;
    if start < low || end > high {
        return Err(RangeError::OutOfBounds);
    }
    Ok(start..end)
}
