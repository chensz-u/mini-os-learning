#![no_std]
#![no_main]
use mini_user::*;
#[path = "../directory_test_support.rs"]
mod support;
use support::*;
static DATA: [u8; 32768] = [0x5a; 32768];
const NAMES: [&str; 32] = [
    "q00", "q01", "q02", "q03", "q04", "q05", "q06", "q07", "q08", "q09", "q10", "q11", "q12",
    "q13", "q14", "q15", "q16", "q17", "q18", "q19", "q20", "q21", "q22", "q23", "q24", "q25",
    "q26", "q27", "q28", "q29", "q30", "q31",
];
fn cycle(n: usize) -> (u64, u64, u64, FsInfo) {
    assert_eq!(dm("ds"), 0);
    assert_eq!(dc("ds"), 0);
    let directory = identity(".");
    let f = create("data", b"x");
    let mut left = n - 1;
    while left > 0 {
        let count = left.min(DATA.len());
        assert_eq!(write(f, &DATA[..count]), count as isize);
        left -= count;
    }
    let inode = identity("data");
    let cwd = current();
    let occupied = stats();
    assert_eq!(close(f), 0);
    assert_eq!(unlink("data"), 0);
    assert_eq!(dc("/"), 0);
    assert_eq!(dr("ds"), 0);
    (directory, inode, cwd, occupied)
}
fn quota() {
    assert_eq!(dm("qa"), 0);
    assert_eq!(dm("qb"), 0);
    assert_eq!(dc("qa"), 0);
    let base = stats();
    let reserve = create("/qb/retry", b"");
    let mut left = base.quota_bytes - base.logical_bytes;
    let mut used = 0;
    let mut victim = 0;
    while left > 0 {
        let f = create(NAMES[used], b"");
        let count = left.min(base.file_limit_bytes) as usize;
        let mut n = count;
        while n > 0 {
            let k = n.min(DATA.len());
            assert_eq!(write(f, &DATA[..k]), k as isize);
            n -= k;
        }
        if used == 0 {
            victim = f;
        } else {
            assert_eq!(close(f), 0);
        }
        used += 1;
        left -= count as u64;
    }
    assert_eq!(stats().logical_bytes, base.quota_bytes);
    assert_eq!(unlink(NAMES[0]), 0);
    assert_eq!(stats().logical_bytes, base.quota_bytes);
    let before = stats();
    assert_eq!(write(reserve, b"q"), ENOSPC);
    restored(before);
    line(format_args!(
        "USER directoryspace quota stage=held logical={} quota={} result=-28 unlinked={}\n",
        before.logical_bytes, before.quota_bytes, before.unlinked_files
    ));
    assert_eq!(close(victim), 0);
    assert_eq!(write(reserve, b"q"), 1);
    assert_eq!(close(reserve), 0);
    content("/qb/retry", b"q");
    let after = stats();
    assert_eq!(
        after.logical_bytes,
        base.quota_bytes - base.file_limit_bytes + 1
    );
    line(format_args!(
        "USER directoryspace quota stage=released logical={} quota={} result=1 unlinked={}\n",
        after.logical_bytes, after.quota_bytes, after.unlinked_files
    ));
    for p in &NAMES[1..used] {
        assert_eq!(unlink(p), 0);
    }
    assert_eq!(unlink("/qb/retry"), 0);
    assert_eq!(dc("/"), 0);
    assert_eq!(dr("qa"), 0);
    assert_eq!(dr("qb"), 0);
}
fn capacity(base: FsInfo) {
    assert_eq!(dm("ga"), 0);
    assert_eq!(dm("gb"), 0);
    let count = 64 - base.visible_files as usize - 2;
    assert!(count <= 32);
    for (i, p) in NAMES[..count].iter().enumerate() {
        assert_eq!(dc(if i % 2 == 0 { "/ga" } else { "/gb" }), 0);
        assert_eq!(dm(p), 0);
    }
    assert_eq!(dm("overflow"), ENOSPC);
    let full = stats();
    assert_eq!(full.free_inodes, base.free_inodes - count as u64 - 2);
    line(format_args!("USER directoryspace capacity names=64 directories={} result=-28 free_inodes={} baseline_inodes={}\n",count+2,full.free_inodes,base.free_inodes));
    assert_eq!(dc("/ga"), 0);
    assert_eq!(dr(NAMES[0]), 0);
    assert_eq!(dm("overflow"), 0);
    assert_eq!(dr("overflow"), 0);
    for (i, p) in NAMES[1..count].iter().enumerate() {
        assert_eq!(dc(if (i + 1) % 2 == 0 { "/ga" } else { "/gb" }), 0);
        assert_eq!(dr(p), 0);
    }
    assert_eq!(dc("/"), 0);
    assert_eq!(dr("ga"), 0);
    assert_eq!(dr("gb"), 0);
    restored(base);
    line(format_args!(
        "USER directoryspace capacity-retry result=0 restored=1\n"
    ));
}
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    // Warm root slots and bitmap/cache paths before exact comparisons.
    let warm_count = (64 - stats().visible_files as usize).min(NAMES.len());
    for p in &NAMES[..warm_count] {
        let f = create(p, b"");
        assert_eq!(close(f), 0);
    }
    for p in &NAMES[..warm_count] {
        assert_eq!(unlink(p), 0);
    }
    cycle(1048576);
    let base = stats();
    let mem = memory();
    snapshot("baseline", 0);
    for round in 1..=100 {
        let bytes = [1, 29 * 512, 157 * 512, 1048576][(round - 1) % 4];
        let (directory, inode, cwd, occupied) = cycle(bytes);
        line(format_args!(
            "USER directoryspace occupied round={} directory={} inode={} cwd={} bytes={} free_blocks={} free_inodes={} visible={} logical={} unlinked={} opens={} fds={}\n",
            round,
            directory,
            inode,
            cwd,
            bytes,
            occupied.free_data_blocks,
            occupied.free_inodes,
            occupied.visible_files,
            occupied.logical_bytes,
            occupied.unlinked_files,
            occupied.open_descriptions,
            occupied.open_file_fds
        ));
        restored(base);
        let now = memory();
        assert_eq!(now.frames, mem.frames);
        assert_eq!(now.used, mem.used);
        assert_eq!(tasks().1, 1);
        snapshot("round", round);
    }
    for point in 0..3 {
        assert_eq!(dm("allocation"), 0);
        assert_eq!(dc("allocation"), 0);
        for p in &NAMES[..15] {
            let f = create(p, b"");
            assert_eq!(close(f), 0);
        }
        let before = stats();
        let before_mem = memory();
        snapshot("rollback-before", point);
        assert_eq!(dp(3, point, 0), 0);
        let result = dm("allocfail");
        assert_eq!(result, ENOSPC);
        assert_eq!(open("allocfail", 0), ENOENT);
        restored(before);
        let after_mem = memory();
        assert_eq!(before_mem.frames, after_mem.frames);
        assert_eq!(before_mem.used, after_mem.used);
        snapshot("rollback-after", point);
        let attempts = dp(4, 0, 0);
        let fired = dp(5, 0, 0);
        let active = dp(6, 0, 0);
        assert_eq!(attempts, point as u64 + 1);
        assert_eq!(fired, 1);
        assert_eq!(active, 0);
        line(format_args!("USER directoryspace rollback point={} attempts={} fired={} active={} result={} absent=-2\n",point,attempts,fired,active,result));
        assert_eq!(dm("allocfail"), 0);
        assert_eq!(dr("allocfail"), 0);
        for p in &NAMES[..15] {
            assert_eq!(unlink(p), 0);
        }
        assert_eq!(dc("/"), 0);
        assert_eq!(dr("allocation"), 0);
        restored(base);
        line(format_args!(
            "USER directoryspace retry point={} result=0 restored=1\n",
            point
        ));
    }
    capacity(base);
    quota();
    restored(base);
    snapshot("final", 100);
    line(format_args!("USER directoryspace complete rounds=100\n"));
    0
}
