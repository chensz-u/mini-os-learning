//! Read-only validation of the fixed MiniOS image format, before typed access.
use super::{valid_name, BLOCKS};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const BLOCK: usize = 512;
const INODES: usize = 4096;
const DATA_START: usize = 1042;
const DATA_BLOCKS: usize = 64494;
const MAX_BLOCKS: usize = 28 + 128 + 128 * 128;

fn word(bytes: &[u8], offset: usize) -> usize {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize
}

fn bit(bytes: &[u8], start: usize, id: usize) -> bool {
    bytes[start * BLOCK + id / 8] & (1 << (id % 8)) != 0
}

struct Inode {
    size: usize,
    directory: bool,
    blocks: Vec<usize>,
}

struct Scan<'a> {
    bytes: &'a [u8],
    owners: BTreeMap<usize, usize>,
}

impl Scan<'_> {
    fn claim(&mut self, block: usize, inode: usize) -> Result<(), String> {
        if !(DATA_START..DATA_START + DATA_BLOCKS).contains(&block) {
            return Err(format!("check: block range: inode {inode} block {block}"));
        }
        if !bit(self.bytes, 1026, block - DATA_START) {
            return Err(format!(
                "check: bitmap: inode {inode} references free block {block}"
            ));
        }
        if let Some(other) = self.owners.insert(block, inode) {
            return Err(format!(
                "check: duplicate block {block}: inodes {other} and {inode}"
            ));
        }
        Ok(())
    }

    // A fixed-size pointer list has either a live prefix or zeroed unused slots.
    fn pointers(
        &mut self,
        offset: usize,
        slots: usize,
        used: usize,
        inode: usize,
    ) -> Result<Vec<usize>, String> {
        let mut result = Vec::with_capacity(used);
        for slot in 0..slots {
            let block = word(self.bytes, offset + slot * 4);
            if slot < used {
                self.claim(block, inode)?;
                result.push(block);
            } else if block != 0 {
                return Err(format!("check: unused pointer: inode {inode} slot {slot}"));
            }
        }
        Ok(result)
    }

    fn inode(&mut self, id: usize) -> Result<Inode, String> {
        let offset = 2 * BLOCK + id * 128;
        let size = word(self.bytes, offset);
        let kind = word(self.bytes, offset + 124);
        if kind > 1 || size > MAX_BLOCKS * BLOCK || (kind == 1 && size % 32 != 0) {
            return Err(format!("check: inode shape: {id} type={kind} size={size}"));
        }
        let count = size.div_ceil(BLOCK);
        let mut blocks = self.pointers(offset + 4, 28, count.min(28), id)?;
        let singles = self.pointers(offset + 116, 1, usize::from(count > 28), id)?;
        if let Some(table) = singles.first() {
            blocks.extend(self.pointers(table * BLOCK, 128, (count - 28).min(128), id)?);
        }
        let doubles = self.pointers(offset + 120, 1, usize::from(count > 156), id)?;
        if let Some(table) = doubles.first() {
            let mut remaining = count - 156;
            let tables = self.pointers(table * BLOCK, 128, remaining.div_ceil(128), id)?;
            for table in tables {
                let used = remaining.min(128);
                blocks.extend(self.pointers(table * BLOCK, 128, used, id)?);
                remaining -= used;
            }
        }
        Ok(Inode {
            size,
            directory: kind == 1,
            blocks,
        })
    }
}

fn validate(bytes: &[u8]) -> Result<(usize, usize), String> {
    let expected = [0x3b80_0001usize, BLOCKS as usize, 1, 1024, 16, DATA_BLOCKS];
    if bytes.len() != BLOCKS as usize * BLOCK
        || !expected
            .iter()
            .enumerate()
            .all(|(i, v)| word(bytes, i * 4) == *v)
    {
        return Err("check: unsupported or damaged image layout".into());
    }
    let mut scan = Scan {
        bytes,
        owners: BTreeMap::new(),
    };
    let mut inodes = BTreeMap::new();
    for id in 0..INODES {
        // A free slot is later borrowed as DiskInode before initialize() writes
        // its fields. Its enum representation must be valid even when unused.
        if word(bytes, 2 * BLOCK + id * 128 + 124) > 1 {
            return Err(format!(
                "check: inode type: invalid representation in slot {id}"
            ));
        }
        if bit(bytes, 1, id) {
            inodes.insert(id, scan.inode(id)?);
        }
    }
    if !inodes.get(&0).is_some_and(|root| root.directory) {
        return Err("check: root must be an allocated directory".into());
    }
    for id in 0..DATA_BLOCKS {
        if bit(bytes, 1026, id) != scan.owners.contains_key(&(DATA_START + id)) {
            return Err(format!(
                "check: bitmap: allocated block {} has no owner",
                DATA_START + id
            ));
        }
    }
    let mut visited = BTreeSet::from([0]);
    let mut pending = vec![(0, 0)];
    while let Some((id, parent)) = pending.pop() {
        let inode = &inodes[&id];
        if !inode.directory {
            continue;
        }
        if id != 0 && inode.size < 32 {
            return Err(format!("check: parent entry missing: inode {id}"));
        }
        let mut names = BTreeSet::new();
        for slot in 0..inode.size / 32 {
            let offset = inode.blocks[slot * 32 / BLOCK] * BLOCK + slot * 32 % BLOCK;
            let entry = &bytes[offset..offset + 32];
            let end = entry[..28].iter().position(|b| *b == 0).ok_or_else(|| {
                format!("check: directory name is not terminated: inode {id} slot {slot}")
            })?;
            let name = std::str::from_utf8(&entry[..end])
                .map_err(|_| format!("check: directory name encoding: inode {id} slot {slot}"))?;
            let child = word(entry, 28);
            if id != 0 && slot == 0 {
                if name != ".." || child != parent {
                    return Err(format!("check: parent mismatch: inode {id}"));
                }
                continue;
            }
            if name.is_empty() {
                if entry.iter().any(|b| *b != 0) {
                    return Err(format!(
                        "check: nonzero empty directory entry: inode {id} slot {slot}"
                    ));
                }
                continue;
            }
            if !valid_name(name) || !names.insert(name) {
                return Err(format!(
                    "check: invalid or duplicate directory name: inode {id} slot {slot}"
                ));
            }
            if !inodes.contains_key(&child) {
                return Err(format!(
                    "check: directory references unallocated inode {child}"
                ));
            }
            if !visited.insert(child) {
                return Err(format!("check: cyclic or multiply named inode {child}"));
            }
            pending.push((child, id));
        }
    }
    if visited.len() != inodes.len() {
        return Err(
            "check: unreachable allocated inode; image may not have shut down cleanly".into(),
        );
    }
    Ok((inodes.len(), scan.owners.len()))
}

pub fn file(file: &mut File) -> Result<(usize, usize), String> {
    if file.metadata().map_err(|e| e.to_string())?.len() != BLOCKS as u64 * BLOCK as u64 {
        return Err("check: image must be exactly 32 MiB".into());
    }
    file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    let mut bytes = vec![0; BLOCKS as usize * BLOCK];
    file.read_exact(&mut bytes)
        .map_err(|e| format!("check: read: {e}"))?;
    validate(&bytes)
}

pub fn run(path: &Path) -> Result<(), String> {
    if !fs::symlink_metadata(path)
        .map_err(|e| e.to_string())?
        .file_type()
        .is_file()
    {
        return Err("check: image must be a regular file, not a device or symlink".into());
    }
    let (inodes, blocks) = file(&mut File::open(path).map_err(|e| e.to_string())?)?;
    println!("[fs-check] consistent: {inodes} allocated inodes, {blocks} owned data/index blocks; read-only");
    Ok(())
}
