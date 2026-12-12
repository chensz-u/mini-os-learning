//! Fixed little-endian format. All checks cover canonical bytes, not Rust layouts.
use super::{Entry, Sector, MAX_RECORDS, ORPHANS};
use crate::{FsError, BLOCK_SZ};
use core::convert::TryInto;

const SEAL: usize = BLOCK_SZ - 4;
const CONTROL: &[u8; 8] = b"MINIVOL1";
const COMMIT: &[u8; 8] = b"MINIRDO1";

fn crc32(mut crc: u32, bytes: &[u8]) -> u32 {
    for &byte in bytes {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    crc
}

fn seal(bytes: &mut Sector) {
    let crc = !crc32(!0, &bytes[..SEAL]);
    bytes[SEAL..].copy_from_slice(&crc.to_le_bytes());
}

pub(super) fn control(ids: &[u16; ORPHANS]) -> Sector {
    let mut block = [0; BLOCK_SZ];
    block[..8].copy_from_slice(CONTROL);
    for (data, id) in block[8..].chunks_exact_mut(2).zip(ids) {
        data.copy_from_slice(&id.to_le_bytes());
    }
    seal(&mut block);
    block
}

pub(super) fn decode_control(bytes: &Sector) -> Result<[u16; ORPHANS], FsError> {
    let mut ids = [0; ORPHANS];
    for (i, pair) in bytes[8..].chunks_exact(2).take(ORPHANS).enumerate() {
        let id = u16::from_le_bytes(pair.try_into().unwrap());
        if id >= 4096 || (id != 0 && ids[..i].contains(&id)) {
            return Err(FsError::Corrupt);
        }
        ids[i] = id;
    }
    if control(&ids) != *bytes {
        return Err(FsError::Corrupt);
    }
    Ok(ids)
}

pub(super) fn marker(entries: &[Entry]) -> Sector {
    let mut block = [0; BLOCK_SZ];
    block[..8].copy_from_slice(COMMIT);
    block[8..12].copy_from_slice(&(entries.len() as u32).to_le_bytes());
    let mut crc = !0;
    for entry in entries {
        crc = crc32(crc, &entry.destination.to_le_bytes());
        crc = crc32(crc, &entry.bytes);
    }
    block[12..16].copy_from_slice(&(!crc).to_le_bytes());
    seal(&mut block);
    block
}

pub(super) fn record_count(header: &Sector) -> Result<usize, FsError> {
    let n = u32::from_le_bytes(header[8..12].try_into().unwrap()) as usize;
    if &header[..8] != COMMIT
        || !(1..=MAX_RECORDS).contains(&n)
        || header[SEAL..] != (!crc32(!0, &header[..SEAL])).to_le_bytes()
    {
        return Err(FsError::Corrupt);
    }
    Ok(n)
}
