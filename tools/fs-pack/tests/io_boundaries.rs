use easy_fs::{BlockDevice, EasyFileSystem, FsError, BLOCK_SZ};
use std::sync::{Arc, Mutex};

struct MemoryDisk(Mutex<Vec<[u8; BLOCK_SZ]>>);

impl BlockDevice for MemoryDisk {
    fn read_block(&self, block: usize, bytes: &mut [u8]) {
        bytes.copy_from_slice(&self.0.lock().unwrap()[block]);
    }
    fn write_block(&self, block: usize, bytes: &[u8]) {
        self.0.lock().unwrap()[block].copy_from_slice(bytes);
    }
}

fn disk(blocks: usize) -> Arc<MemoryDisk> {
    Arc::new(MemoryDisk(Mutex::new(vec![[0; BLOCK_SZ]; blocks])))
}

#[test]
fn reads_beyond_eof_do_not_overflow_or_touch_the_destination() {
    let fs = EasyFileSystem::create(disk(1200), 1200, 1);
    let root = EasyFileSystem::root_inode(&fs);
    let file = root.create_checked("boundary").unwrap();
    file.try_write_at(0, b"abc").unwrap();
    let baseline = root.space_info();
    for offset in [3, 4, usize::MAX / 2, usize::MAX - 1, usize::MAX] {
        let mut bytes = [0xa5; 8];
        assert_eq!(file.read_at(offset, &mut bytes), 0, "offset={offset}");
        assert_eq!(bytes, [0xa5; 8], "offset={offset}");
        assert_eq!(file.read_at(offset, &mut []), 0, "empty offset={offset}");
    }
    let mut tail = [0xa5; 8];
    assert_eq!(file.read_at(2, &mut tail), 1);
    assert_eq!(tail, [b'c', 0xa5, 0xa5, 0xa5, 0xa5, 0xa5, 0xa5, 0xa5]);
    assert_eq!(root.space_info(), baseline);
    file.try_clear().unwrap();
    let mut empty = [0xa5; 8];
    assert_eq!(file.read_at(usize::MAX, &mut empty), 0);
    assert_eq!(empty, [0xa5; 8]);
}

fn next(state: &mut u32) -> u32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    *state
}

#[test]
fn failed_gap_growth_preserves_bytes_and_space_then_retries() {
    let fs = EasyFileSystem::create(disk(1031), 1031, 1);
    let root = EasyFileSystem::root_inode(&fs);
    for name in ["file", "filler"] {
        root.create_checked(name).unwrap();
        root.detach(name).unwrap().reclaim().unwrap();
    }
    let baseline = root.space_info();
    let file = root.create_checked("file").unwrap();
    let filler = root.create_checked("filler").unwrap();
    file.try_write_at(0, b"old").unwrap();
    filler.try_write_at(0, &vec![7; 2 * BLOCK_SZ]).unwrap();
    drop(filler);
    let full = root.space_info();
    assert_eq!(full.free_data_blocks, 0);
    assert_eq!(file.try_write_at(BLOCK_SZ, b"X"), Err(FsError::NoSpace));
    assert_eq!(file.size(), 3);
    assert_eq!(root.space_info(), full);
    let mut bytes = [0xa5; BLOCK_SZ + 1];
    assert_eq!(file.read_at(0, &mut bytes), 3);
    assert_eq!(&bytes[..3], b"old");
    assert!(bytes[3..].iter().all(|b| *b == 0xa5));
    root.detach("filler").unwrap().reclaim().unwrap();
    assert_eq!(file.try_write_at(BLOCK_SZ, b"X"), Ok(1));
    assert_eq!(file.read_at(0, &mut bytes), BLOCK_SZ + 1);
    assert_eq!(&bytes[..3], b"old");
    assert!(bytes[3..BLOCK_SZ].iter().all(|b| *b == 0));
    assert_eq!(bytes[BLOCK_SZ], b'X');
    drop(file);
    root.detach("file").unwrap().reclaim().unwrap();
    assert_eq!(root.space_info(), baseline);
}

#[test]
fn fixed_seed_io_sequences_match_a_byte_vector_and_restore_space() {
    for seed in [0x12345678u32, 0x76543210, 0xdeadbeef, 0x10203040] {
        let device = disk(1400);
        let fs = EasyFileSystem::create(device.clone(), 1400, 1);
        let root = EasyFileSystem::root_inode(&fs);
        root.create_checked("model").unwrap();
        root.detach("model").unwrap().reclaim().unwrap();
        let baseline = root.space_info();
        let file = root.create_checked("model").unwrap();
        let mut expected = Vec::new();
        let mut state = seed;
        let mut trace = Vec::new();
        // Force both index transitions instead of hoping the PRNG reaches them.
        for offset in [0, 28 * BLOCK_SZ - 1, 156 * BLOCK_SZ - 1] {
            trace.push(format!("index-boundary write offset={offset} len=2"));
            assert_eq!(
                file.try_write_at(offset, &[0x3c, 0x5a]),
                Ok(2),
                "seed={seed:#x} {trace:?}"
            );
            expected.resize(offset + 2, 0);
            expected[offset..offset + 2].copy_from_slice(&[0x3c, 0x5a]);
            let mut bytes = [0; 2];
            assert_eq!(
                file.read_at(offset, &mut bytes),
                2,
                "seed={seed:#x} {trace:?}"
            );
            assert_eq!(bytes, [0x3c, 0x5a], "seed={seed:#x} {trace:?}");
        }
        for step in 0..96 {
            let operation = next(&mut state) % 8;
            let offset = next(&mut state) as usize % (158 * BLOCK_SZ);
            let length = next(&mut state) as usize % (BLOCK_SZ + 17) + 1;
            trace.push(format!(
                "{step}: op={operation} offset={offset} len={length}"
            ));
            match operation {
                0 => {
                    assert_eq!(file.try_clear(), Ok(()), "seed={seed:#x} {trace:?}");
                    expected.clear();
                }
                1 => {
                    let before = root.space_info();
                    assert_eq!(
                        file.try_write_at(usize::MAX, b"x"),
                        Err(FsError::Invalid),
                        "seed={seed:#x} {trace:?}"
                    );
                    assert_eq!(root.space_info(), before, "seed={seed:#x} {trace:?}");
                }
                2..=5 => {
                    let bytes: Vec<u8> = (0..length).map(|_| next(&mut state) as u8).collect();
                    assert_eq!(
                        file.try_write_at(offset, &bytes),
                        Ok(length),
                        "seed={seed:#x} {trace:?}"
                    );
                    if expected.len() < offset + length {
                        expected.resize(offset + length, 0);
                    }
                    expected[offset..offset + length].copy_from_slice(&bytes);
                }
                _ => {
                    let mut bytes = vec![0xa5; length];
                    let count = expected.len().saturating_sub(offset).min(length);
                    assert_eq!(
                        file.read_at(offset, &mut bytes),
                        count,
                        "seed={seed:#x} {trace:?}"
                    );
                    if count != 0 {
                        assert_eq!(
                            &bytes[..count],
                            &expected[offset..offset + count],
                            "seed={seed:#x} {trace:?}"
                        );
                    }
                    assert!(
                        bytes[count..].iter().all(|b| *b == 0xa5),
                        "seed={seed:#x} {trace:?}"
                    );
                }
            }
            assert_eq!(file.size(), expected.len(), "seed={seed:#x} {trace:?}");
            let mut all = vec![0xa5; expected.len() + 7];
            assert_eq!(
                file.read_at(0, &mut all),
                expected.len(),
                "seed={seed:#x} {trace:?}"
            );
            assert_eq!(
                &all[..expected.len()],
                expected.as_slice(),
                "seed={seed:#x} {trace:?}"
            );
            assert_eq!(
                &all[expected.len()..],
                &[0xa5; 7],
                "seed={seed:#x} {trace:?}"
            );
        }
        // Reconstruct from copied backing bytes with a different cache identity.
        let saved = Arc::new(MemoryDisk(Mutex::new(device.0.lock().unwrap().clone())));
        let reopened = EasyFileSystem::root_inode(&EasyFileSystem::open(saved));
        let copy = reopened.find("model").unwrap();
        assert_eq!(copy.size(), expected.len(), "seed={seed:#x} {trace:?}");
        let mut bytes = vec![0; expected.len()];
        assert_eq!(
            copy.read_at(0, &mut bytes),
            expected.len(),
            "seed={seed:#x} {trace:?}"
        );
        assert_eq!(bytes, expected, "seed={seed:#x} {trace:?}");
        drop(file);
        root.detach("model").unwrap().reclaim().unwrap();
        assert_eq!(root.space_info(), baseline, "seed={seed:#x} {trace:?}");
    }
}
