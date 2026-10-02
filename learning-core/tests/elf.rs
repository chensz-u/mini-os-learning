use learning_core::elf::{ElfImage, Segment};

const LOW: usize = 0x10000;
const HIGH: usize = 0x700000;
const PH: usize = 64;

fn put16(data: &mut [u8], offset: usize, value: u16) {
    data[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn put32(data: &mut [u8], offset: usize, value: u32) {
    data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn put64(data: &mut [u8], offset: usize, value: u64) {
    data[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

fn valid_elf() -> Vec<u8> {
    let mut data = vec![0; 0x2004];
    data[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    put16(&mut data, 16, 2);
    put16(&mut data, 18, 243);
    put32(&mut data, 20, 1);
    put64(&mut data, 24, LOW as u64);
    put64(&mut data, 32, PH as u64);
    put16(&mut data, 52, 64);
    put16(&mut data, 54, 56);
    put16(&mut data, 56, 2);
    for (index, flags, file_offset, address) in [(0, 5, 0x1000, 0x10000), (1, 6, 0x2000, 0x12000)] {
        let offset = PH + index * 56;
        put32(&mut data, offset, 1);
        put32(&mut data, offset + 4, flags);
        put64(&mut data, offset + 8, file_offset);
        put64(&mut data, offset + 16, address);
        put64(&mut data, offset + 32, 4);
        put64(&mut data, offset + 40, 0x1000);
        put64(&mut data, offset + 48, 0x1000);
    }
    data
}

#[test]
fn parses_valid_image_and_iterates_every_load_segment() {
    let data = valid_elf();
    let image = ElfImage::parse(&data, LOW, HIGH).unwrap();
    assert_eq!(image.entry(), LOW);
    let segments: Vec<_> = image.segments().collect();
    assert_eq!(
        segments,
        vec![
            Segment {
                virtual_addr: 0x10000,
                file_offset: 0x1000,
                file_size: 4,
                memory_size: 0x1000,
                flags: 5
            },
            Segment {
                virtual_addr: 0x12000,
                file_offset: 0x2000,
                file_size: 4,
                memory_size: 0x1000,
                flags: 6
            },
        ]
    );
    assert_eq!(image.segments().count(), 2);
}

#[test]
fn rejects_empty_and_truncated_headers() {
    for length in [0, 1, 63] {
        assert!(ElfImage::parse(&vec![0; length], LOW, HIGH).is_err());
    }
}

#[test]
fn rejects_bad_magic_and_non_riscv_elf64_little_endian_format() {
    for (offset, value) in [(0, 0), (4, 1), (5, 2), (6, 0), (16, 3), (18, 62), (20, 0)] {
        let mut data = valid_elf();
        data[offset] = value;
        assert!(
            ElfImage::parse(&data, LOW, HIGH).is_err(),
            "offset {offset}"
        );
    }
}

#[test]
fn rejects_incorrect_header_sizes() {
    for (offset, value) in [(52, 63), (54, 55)] {
        let mut data = valid_elf();
        put16(&mut data, offset, value);
        assert!(ElfImage::parse(&data, LOW, HIGH).is_err());
    }
}

#[test]
fn rejects_zero_or_excessive_program_header_count() {
    for count in [0, 129] {
        let mut data = valid_elf();
        put16(&mut data, 56, count);
        assert!(ElfImage::parse(&data, LOW, HIGH).is_err());
    }
}

#[test]
fn rejects_outside_or_overflowing_program_header_table() {
    for offset in [0x2000, u64::MAX] {
        let mut data = valid_elf();
        put64(&mut data, 32, offset);
        assert!(ElfImage::parse(&data, LOW, HIGH).is_err());
    }
}

#[test]
fn rejects_truncated_program_header_table() {
    let mut data = valid_elf();
    data.truncate(PH + 56 + 55);
    assert!(ElfImage::parse(&data, LOW, HIGH).is_err());
}

#[test]
fn iterator_skips_non_load_headers() {
    let mut data = valid_elf();
    put32(&mut data, PH + 56, 4);
    assert_eq!(
        ElfImage::parse(&data, LOW, HIGH)
            .unwrap()
            .segments()
            .count(),
        1
    );
}

#[test]
fn rejects_images_without_load_segments() {
    let mut data = valid_elf();
    put32(&mut data, PH, 0);
    put32(&mut data, PH + 56, 4);
    assert!(ElfImage::parse(&data, LOW, HIGH).is_err());
}

#[test]
fn rejects_file_size_larger_than_memory() {
    let mut data = valid_elf();
    put64(&mut data, PH + 40, 3);
    assert!(ElfImage::parse(&data, LOW, HIGH).is_err());
}

#[test]
fn rejects_empty_load_memory() {
    let mut data = valid_elf();
    put64(&mut data, PH + 32, 0);
    put64(&mut data, PH + 40, 0);
    assert!(ElfImage::parse(&data, LOW, HIGH).is_err());
}

#[test]
fn accepts_zero_file_size_for_nonempty_bss() {
    let mut data = valid_elf();
    put64(&mut data, PH + 56 + 32, 0);
    let image = ElfImage::parse(&data, LOW, HIGH).unwrap();
    assert_eq!(image.segments().nth(1).unwrap().file_size, 0);
}

#[test]
fn rejects_file_ranges_outside_data_or_with_overflow() {
    for (offset, size) in [(0x2004, 1), (u64::MAX, 2)] {
        let mut data = valid_elf();
        put64(&mut data, PH + 8, offset);
        put64(&mut data, PH + 32, size);
        assert!(ElfImage::parse(&data, LOW, HIGH).is_err());
    }
}

#[test]
fn rejects_virtual_ranges_below_above_or_overflowing_user_region() {
    for address in [0xf000, HIGH as u64, u64::MAX - 15] {
        let mut data = valid_elf();
        put64(&mut data, PH + 16, address);
        assert!(ElfImage::parse(&data, LOW, HIGH).is_err());
    }
}

#[test]
fn accepts_segment_ending_at_exclusive_user_limit() {
    let mut data = valid_elf();
    put64(&mut data, PH + 56 + 16, (HIGH - 0x1000) as u64);
    assert!(ElfImage::parse(&data, LOW, HIGH).is_ok());
}

#[test]
fn rejects_invalid_user_region() {
    let data = valid_elf();
    assert!(ElfImage::parse(&data, HIGH, LOW).is_err());
    assert!(ElfImage::parse(&data, LOW, LOW).is_err());
}

#[test]
fn rejects_unmatched_page_offsets() {
    let mut data = valid_elf();
    put64(&mut data, PH + 16, LOW as u64 + 1);
    assert!(ElfImage::parse(&data, LOW, HIGH).is_err());
}

#[test]
fn accepts_matching_nonzero_page_offsets() {
    let mut data = valid_elf();
    put64(&mut data, PH + 8, 0x1002);
    put64(&mut data, PH + 16, LOW as u64 + 2);
    put64(&mut data, 24, LOW as u64 + 2);
    assert!(ElfImage::parse(&data, LOW, HIGH).is_ok());
}

#[test]
fn rejects_odd_instruction_entry() {
    let mut data = valid_elf();
    put64(&mut data, 24, LOW as u64 + 1);
    assert!(ElfImage::parse(&data, LOW, HIGH).is_err());
}

#[test]
fn accepts_read_only_segments() {
    let mut data = valid_elf();
    put32(&mut data, PH + 56 + 4, 4);
    assert!(ElfImage::parse(&data, LOW, HIGH).is_ok());
}

#[test]
fn rejects_write_only_writable_executable_and_unknown_flags() {
    for flags in [0, 1, 2, 3, 7, 0x100] {
        let mut data = valid_elf();
        put32(&mut data, PH + 56 + 4, flags);
        assert!(ElfImage::parse(&data, LOW, HIGH).is_err());
    }
}

#[test]
fn rejects_overlapping_memory_ranges() {
    let mut data = valid_elf();
    put64(&mut data, PH + 56 + 16, LOW as u64);
    assert!(ElfImage::parse(&data, LOW, HIGH).is_err());
}

#[test]
fn rejects_disjoint_ranges_sharing_a_mapped_page() {
    let mut data = valid_elf();
    put64(&mut data, PH + 40, 0x800);
    put64(&mut data, PH + 56 + 8, 0x1800);
    put64(&mut data, PH + 56 + 16, LOW as u64 + 0x800);
    put64(&mut data, PH + 56 + 40, 0x100);
    assert!(ElfImage::parse(&data, LOW, HIGH).is_err());
}

#[test]
fn accepts_adjacent_nonoverlapping_pages() {
    let mut data = valid_elf();
    put64(&mut data, PH + 56 + 16, LOW as u64 + 0x1000);
    assert!(ElfImage::parse(&data, LOW, HIGH).is_ok());
}

#[test]
fn rejects_entry_outside_executable_memory() {
    for entry in [0, LOW as u64 - 1, LOW as u64 + 0x1000, 0x12000, u64::MAX] {
        let mut data = valid_elf();
        put64(&mut data, 24, entry);
        assert!(ElfImage::parse(&data, LOW, HIGH).is_err());
    }
}

#[test]
fn accepts_entry_in_executable_bss_memory() {
    let mut data = valid_elf();
    put64(&mut data, 24, LOW as u64 + 8);
    assert!(ElfImage::parse(&data, LOW, HIGH).is_ok());
}
