#![no_std]
#![no_main]
use mini_user::*;
#[path = "../unlink_test_support.rs"]
mod support;
use support::*;
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    // Same ELF on both boots: an existing expectation selects read-only recovery.
    let existing = open("ul-expect", 0);
    if existing >= 0 {
        assert_eq!(close(existing as usize), 0);
        let error = exec("unlinkverify");
        panic!("restart exec {}", error);
    }
    assert_eq!(existing, ENOENT);
    commands();
    let keep = create("ul-keep", b"keep-content");
    assert_eq!(close(keep), 0);
    let old = create("ul-reborn", b"old-content");
    assert_eq!(unlink("ul-reborn"), 0);
    let new = create("ul-reborn", b"new-content");
    assert_eq!(close(new), 0);
    assert_eq!(close(old), 0);
    let record = create("ul-expect", &[0; 112]);
    assert_eq!(close(record), 0);
    let warm = create("ul-ghost", b"warm");
    assert_eq!(close(warm), 0);
    assert_eq!(unlink("ul-ghost"), 0);
    let expected = stats();
    let record = opened("ul-expect", OPEN_WRITE_ONLY);
    let bytes =
        unsafe { core::slice::from_raw_parts(&expected as *const FsInfo as *const u8, 112) };
    assert_eq!(write(record, bytes), 112);
    assert_eq!(close(record), 0);
    let ghost = create("ul-ghost", b"shutdown-held-deleted");
    let inode = probe(0, ghost);
    assert_eq!(unlink("ul-ghost"), 0);
    absent("ul-ghost");
    assert_eq!(probe(3, ghost), 1);
    line(format_args!("USER unlinkshutdown expected free_blocks={} free_inodes={} visible={} logical={} ghost_inode={}\n",expected.free_data_blocks,expected.free_inodes,expected.visible_files,expected.logical_bytes,inode));
    let held = stats();
    assert_eq!(held.logical_bytes, expected.logical_bytes + 21);
    assert_eq!(held.unlinked_files, 1);
    line(format_args!("USER unlinkshutdown held free_blocks={} free_inodes={} visible={} logical={} unlinked={} opens={} fds={}\n",held.free_data_blocks,held.free_inodes,held.visible_files,held.logical_bytes,held.unlinked_files,held.open_descriptions,held.open_file_fds));
    // Deliberately retain ghost: shutdown must close every task's descriptors.
    syscall(SHUTDOWN, [0; 3]);
    panic!("shutdown returned")
}
