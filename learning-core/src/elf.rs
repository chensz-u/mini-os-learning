//! Allocation-free validation of executable ELF64 little-endian RISC-V images.

const ELF_HEADER_SIZE: usize = 64;
const PROGRAM_HEADER_SIZE: usize = 56;
const MAX_PROGRAM_HEADERS: usize = 128;
const PT_LOAD: u32 = 1;
const PAGE_SIZE: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElfError {
    Truncated,
    UnsupportedFormat,
    InvalidHeader,
    IntegerOverflow,
    InvalidUserBounds,
    InvalidSegment,
    SegmentOutOfBounds,
    MisalignedSegment,
    InvalidFlags,
    OverlappingSegments,
    NoLoadSegments,
    InvalidEntry,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    pub virtual_addr: usize,
    pub file_offset: usize,
    pub file_size: usize,
    pub memory_size: usize,
    pub flags: u8,
}

/// An immutable image whose loadable segments have all been validated.
pub struct ElfImage<'a> {
    data: &'a [u8],
    entry: usize,
    phoff: usize,
    phnum: usize,
}

impl<'a> ElfImage<'a> {
    pub fn parse(data: &'a [u8], user_low: usize, user_high: usize) -> Result<Self, ElfError> {
        if user_low >= user_high {
            return Err(ElfError::InvalidUserBounds);
        }
        if data.len() < ELF_HEADER_SIZE {
            return Err(ElfError::Truncated);
        }
        if &data[..7] != b"\x7fELF\x02\x01\x01"
            || read16(data, 16) != 2
            || read16(data, 18) != 243
            || read32(data, 20) != 1
        {
            return Err(ElfError::UnsupportedFormat);
        }
        if read16(data, 52) as usize != ELF_HEADER_SIZE
            || read16(data, 54) as usize != PROGRAM_HEADER_SIZE
        {
            return Err(ElfError::InvalidHeader);
        }

        let entry = address(read64(data, 24))?;
        // RISC-V instructions are at least two-byte aligned; sepc clears bit 0.
        if entry & 1 != 0 {
            return Err(ElfError::InvalidEntry);
        }
        let phoff = address(read64(data, 32))?;
        let phnum = read16(data, 56) as usize;
        if phoff < ELF_HEADER_SIZE || !(1..=MAX_PROGRAM_HEADERS).contains(&phnum) {
            return Err(ElfError::InvalidHeader);
        }
        let table_size = phnum
            .checked_mul(PROGRAM_HEADER_SIZE)
            .ok_or(ElfError::IntegerOverflow)?;
        let table_end = phoff
            .checked_add(table_size)
            .ok_or(ElfError::IntegerOverflow)?;
        if table_end > data.len() {
            return Err(ElfError::Truncated);
        }

        let mut has_load = false;
        let mut executable_entry = false;
        for index in 0..phnum {
            let offset = phoff + index * PROGRAM_HEADER_SIZE;
            if read32(data, offset) != PT_LOAD {
                continue;
            }
            let segment = checked_segment(data, offset, user_low, user_high)?;
            has_load = true;
            let memory_end = segment.virtual_addr + segment.memory_size;
            if segment.flags & 1 != 0 && entry >= segment.virtual_addr && entry < memory_end {
                executable_entry = true;
            }
            for previous in 0..index {
                let previous_offset = phoff + previous * PROGRAM_HEADER_SIZE;
                if read32(data, previous_offset) == PT_LOAD {
                    // Earlier load headers have already passed checked_segment.
                    let other = validated_segment(data, previous_offset);
                    if pages_overlap(segment, other) {
                        return Err(ElfError::OverlappingSegments);
                    }
                }
            }
        }
        if !has_load {
            return Err(ElfError::NoLoadSegments);
        }
        if !executable_entry {
            return Err(ElfError::InvalidEntry);
        }
        Ok(Self {
            data,
            entry,
            phoff,
            phnum,
        })
    }

    pub fn entry(&self) -> usize {
        self.entry
    }

    pub fn segments(&self) -> Segments<'a> {
        Segments {
            data: self.data,
            phoff: self.phoff,
            phnum: self.phnum,
            index: 0,
        }
    }
}

/// Iterates validated PT_LOAD headers without further fallible operations.
pub struct Segments<'a> {
    data: &'a [u8],
    phoff: usize,
    phnum: usize,
    index: usize,
}

impl Iterator for Segments<'_> {
    type Item = Segment;

    fn next(&mut self) -> Option<Self::Item> {
        while self.index < self.phnum {
            let offset = self.phoff + self.index * PROGRAM_HEADER_SIZE;
            self.index += 1;
            if read32(self.data, offset) == PT_LOAD {
                return Some(validated_segment(self.data, offset));
            }
        }
        None
    }
}
fn checked_segment(
    data: &[u8],
    offset: usize,
    user_low: usize,
    user_high: usize,
) -> Result<Segment, ElfError> {
    let flags = read32(data, offset + 4);
    if !matches!(flags, 4 | 5 | 6) {
        return Err(ElfError::InvalidFlags);
    }
    let segment = Segment {
        file_offset: address(read64(data, offset + 8))?,
        virtual_addr: address(read64(data, offset + 16))?,
        file_size: address(read64(data, offset + 32))?,
        memory_size: address(read64(data, offset + 40))?,
        flags: flags as u8,
    };
    if segment.memory_size == 0 || segment.file_size > segment.memory_size {
        return Err(ElfError::InvalidSegment);
    }
    let file_end = segment
        .file_offset
        .checked_add(segment.file_size)
        .ok_or(ElfError::IntegerOverflow)?;
    let memory_end = segment
        .virtual_addr
        .checked_add(segment.memory_size)
        .ok_or(ElfError::IntegerOverflow)?;
    if file_end > data.len() || segment.virtual_addr < user_low || memory_end > user_high {
        return Err(ElfError::SegmentOutOfBounds);
    }
    if segment.virtual_addr % PAGE_SIZE != segment.file_offset % PAGE_SIZE {
        return Err(ElfError::MisalignedSegment);
    }
    Ok(segment)
}

fn pages_overlap(left: Segment, right: Segment) -> bool {
    // Inclusive page indices avoid overflowing when rounding up an address.
    let left_first = left.virtual_addr / PAGE_SIZE;
    let left_last = (left.virtual_addr + left.memory_size - 1) / PAGE_SIZE;
    let right_first = right.virtual_addr / PAGE_SIZE;
    let right_last = (right.virtual_addr + right.memory_size - 1) / PAGE_SIZE;
    left_first <= right_last && right_first <= left_last
}

fn address(value: u64) -> Result<usize, ElfError> {
    usize::try_from(value).map_err(|_| ElfError::IntegerOverflow)
}

// Called only for in-bounds headers whose numeric fields fit usize.
fn validated_segment(data: &[u8], offset: usize) -> Segment {
    Segment {
        flags: read32(data, offset + 4) as u8,
        file_offset: read64(data, offset + 8) as usize,
        virtual_addr: read64(data, offset + 16) as usize,
        file_size: read64(data, offset + 32) as usize,
        memory_size: read64(data, offset + 40) as usize,
    }
}

// Fixed header reads are protected by the complete header/table bounds checks.
fn bytes<const N: usize>(data: &[u8], offset: usize) -> [u8; N] {
    let mut result = [0; N];
    result.copy_from_slice(&data[offset..offset + N]);
    result
}

fn read16(data: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(bytes(data, offset))
}

fn read32(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes(data, offset))
}

fn read64(data: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(bytes(data, offset))
}
