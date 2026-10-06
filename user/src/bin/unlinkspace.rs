#![no_std]
#![no_main]
use mini_user::*;
#[path = "../unlink_test_support.rs"]
mod support;
use support::*;
static CHUNK: [u8; 32768] = [0x5a; 32768];
const NAMES: [&str; 32] = [
    "uq00", "uq01", "uq02", "uq03", "uq04", "uq05", "uq06", "uq07", "uq08", "uq09", "uq10", "uq11",
    "uq12", "uq13", "uq14", "uq15", "uq16", "uq17", "uq18", "uq19", "uq20", "uq21", "uq22", "uq23",
    "uq24", "uq25", "uq26", "uq27", "uq28", "uq29", "uq30", "uq31",
];
fn fill(fd: usize, mut n: usize) {
    while n > 0 {
        let count = n.min(CHUNK.len());
        assert_eq!(write(fd, &CHUNK[..count]), count as isize);
        n -= count;
    }
}
fn cycle(round: usize, n: usize) {
    let fd = create("us-cycle", b"");
    fill(fd, n);
    let id = probe(0, fd);
    let occupied = stats();
    let before = probe(4, 0);
    assert_eq!(unlink("us-cycle"), 0);
    assert_eq!(stats().free_data_blocks, occupied.free_data_blocks);
    assert_eq!(stats().free_inodes, occupied.free_inodes);
    assert_eq!(probe(3, fd), 1);
    let s = stats();
    line(format_args!("USER unlinkspace cycle round={} stage=held inode={} free_blocks={} free_inodes={} visible={} logical={} unlinked={} opens={} fds={} reclaimed={}\n",round,id,s.free_data_blocks,s.free_inodes,s.visible_files,s.logical_bytes,s.unlinked_files,s.open_descriptions,s.open_file_fds,before));
    let replacement = create("us-cycle", b"R");
    assert_ne!(probe(0, replacement), id);
    assert_eq!(close(replacement), 0);
    assert_eq!(unlink("us-cycle"), 0);
    assert_eq!(probe(4, 0), before + 1);
    assert_eq!(close(fd), 0);
    assert_eq!(probe(4, 0), before + 2);
    let s = stats();
    line(format_args!("USER unlinkspace cycle round={} stage=released inode={} free_blocks={} free_inodes={} visible={} logical={} unlinked={} opens={} fds={} reclaimed={}\n",round,id,s.free_data_blocks,s.free_inodes,s.visible_files,s.logical_bytes,s.unlinked_files,s.open_descriptions,s.open_file_fds,probe(4,0)));
}
fn quota(base: FsInfo) {
    let reserve = create("uq-retry", b"");
    let mut remaining = base.quota_bytes - base.logical_bytes;
    let mut used = 0;
    let mut victim = usize::MAX;
    while remaining > 0 {
        assert!(used < NAMES.len());
        let fd = create(NAMES[used], b"");
        let amount = remaining.min(base.file_limit_bytes) as usize;
        fill(fd, amount);
        if used == 0 {
            victim = fd;
        } else {
            assert_eq!(close(fd), 0);
        }
        remaining -= amount as u64;
        used += 1;
    }
    let full = stats();
    assert_eq!(full.logical_bytes, base.quota_bytes);
    let id = probe(0, victim);
    assert_eq!(unlink(NAMES[0]), 0);
    assert_eq!(stats().logical_bytes, base.quota_bytes);
    assert_eq!(write(reserve, b"q"), ENOSPC);
    assert_eq!(read(reserve, &mut [0]), 0);
    let failed = stats();
    assert_eq!(failed.free_data_blocks, full.free_data_blocks);
    assert_eq!(failed.free_inodes, full.free_inodes);
    assert_eq!(failed.visible_files + 1, full.visible_files);
    assert_eq!(failed.logical_bytes, full.logical_bytes);
    line(format_args!("USER unlinkspace quota stage=held inode={} logical={} quota={} free_blocks={} free_inodes={} unlinked={} result=-28 retry_size=0\n",id,failed.logical_bytes,failed.quota_bytes,failed.free_data_blocks,failed.free_inodes,failed.unlinked_files));
    assert_eq!(close(victim), 0);
    assert_eq!(write(reserve, b"q"), 1);
    assert_eq!(close(reserve), 0);
    let check = opened("uq-retry", 0);
    byte(check, b'q');
    assert_eq!(close(check), 0);
    let recovered = stats();
    assert_eq!(
        recovered.logical_bytes,
        base.quota_bytes - base.file_limit_bytes + 1
    );
    line(format_args!("USER unlinkspace quota stage=released inode={} logical={} quota={} free_blocks={} free_inodes={} unlinked={} result=1 retry_size=1\n",id,recovered.logical_bytes,recovered.quota_bytes,recovered.free_data_blocks,recovered.free_inodes,recovered.unlinked_files));
    for name in &NAMES[1..used] {
        assert_eq!(unlink(name), 0);
    }
    assert_eq!(unlink("uq-retry"), 0);
    restored(base);
}
fn buffer_failures() {
    let original = brk(0);
    assert!(original > 0);
    let address = (original as usize + 4095) & !4095;
    assert_eq!(brk(address + 8192), (address + 8192) as isize);
    let fd = create("us-buffer", b"abc");
    assert_eq!(close(fd), 0);
    let fd = opened("us-buffer", OPEN_READ_WRITE);
    assert_eq!(unlink("us-buffer"), 0);
    let id = probe(0, fd);
    let before = stats();
    let mem = memory();
    assert_eq!(syscall(1100, [18, 0, 0]), 0);
    assert_eq!(syscall(READ, [fd, address, 3]), ENOMEM);
    assert_eq!(syscall(1100, [12, 0, 0]), 1);
    assert_eq!(syscall(1100, [13, 0, 0]), 1);
    assert_eq!(syscall(1100, [14, 0, 0]), 0);
    restored(before);
    let after = memory();
    assert_eq!(after.frames, mem.frames);
    assert_eq!(after.used, mem.used);
    assert_eq!(syscall(WRITE, [fd, usize::MAX, 1]), EFAULT);
    restored(before);
    assert_eq!(syscall(READ, [fd, address, 3]), 3);
    let data = unsafe { core::slice::from_raw_parts(address as *const u8, 3) };
    assert_eq!(data, b"abc");
    line(format_args!("USER unlinkspace buffer stage=read inode={} result=-12 attempts=1 fired=1 active=0 bad_write=-14 recovery=abc offset=3\n",id));
    let before = stats();
    let mem = memory();
    assert_eq!(syscall(1100, [18, 0, 0]), 0);
    assert_eq!(syscall(STATFS, [address + 4096, 112, 1]), ENOMEM);
    assert_eq!(syscall(1100, [12, 0, 0]), 1);
    assert_eq!(syscall(1100, [13, 0, 0]), 1);
    assert_eq!(syscall(1100, [14, 0, 0]), 0);
    restored(before);
    let after = memory();
    assert_eq!(after.frames, mem.frames);
    assert_eq!(after.used, mem.used);
    assert_eq!(syscall(STATFS, [address + 4096, 112, 1]), 0);
    let recovered = unsafe { *((address + 4096) as *const FsInfo) };
    assert_eq!(recovered, before);
    line(format_args!("USER unlinkspace buffer stage=statfs inode={} result=-12 attempts=1 fired=1 active=0 recovery=0\n",id));
    assert_eq!(close(fd), 0);
    assert_eq!(brk(original as usize), original);
}
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    // Directory high-water slots and all bitmap/cache paths are stable before baseline.
    for name in NAMES {
        let fd = create(name, b"");
        assert_eq!(close(fd), 0);
    }
    for name in NAMES {
        assert_eq!(unlink(name), 0);
    }
    cycle(0, 1024 * 1024);
    cycle(0, 157 * 512);
    let baseline = stats();
    let mem = memory();
    assert_eq!(tasks().1, 1);
    line(format_args!("USER unlinkspace baseline free_blocks={} free_inodes={} visible={} logical={} unlinked={} opens={} fds={} frames={} heap={} tasks=1\n",baseline.free_data_blocks,baseline.free_inodes,baseline.visible_files,baseline.logical_bytes,baseline.unlinked_files,baseline.open_descriptions,baseline.open_file_fds,mem.frames,mem.used));
    let sizes = [1, 28 * 512, 29 * 512, 156 * 512, 157 * 512, 1024 * 1024];
    for round in 1..=100 {
        let n = sizes[(round - 1) % sizes.len()];
        cycle(round, n);
        restored(baseline);
        let after = memory();
        assert_eq!(after.frames, mem.frames);
        assert_eq!(after.used, mem.used);
        assert_eq!(tasks().1, 1);
        let s = stats();
        line(format_args!("USER unlinkspace round={} bytes={} free_blocks={} free_inodes={} visible={} logical={} unlinked={} opens={} fds={} frames={} heap={} tasks=1\n",round,n,s.free_data_blocks,s.free_inodes,s.visible_files,s.logical_bytes,s.unlinked_files,s.open_descriptions,s.open_file_fds,after.frames,after.used));
    }
    quota(baseline);
    buffer_failures();
    restored(baseline);
    let s = stats();
    let m = memory();
    assert_eq!(m.frames, mem.frames);
    assert_eq!(m.used, mem.used);
    line(format_args!("USER unlinkspace final free_blocks={} free_inodes={} visible={} logical={} unlinked={} opens={} fds={} frames={} heap={} tasks=1\n",s.free_data_blocks,s.free_inodes,s.visible_files,s.logical_bytes,s.unlinked_files,s.open_descriptions,s.open_file_fds,m.frames,m.used));
    line(format_args!("USER unlinkspace complete rounds=100\n"));
    0
}
