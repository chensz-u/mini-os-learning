#![no_std]
#![no_main]
use mini_user::*;
#[path = "../unlink_test_support.rs"]
mod support;
use support::*;
fn content(name: &str, expected: &[u8]) {
    let fd = opened(name, 0);
    let mut b = [0; 64];
    assert_eq!(read(fd, &mut b), expected.len() as isize);
    assert_eq!(&b[..expected.len()], expected);
    assert_eq!(read(fd, &mut b), 0);
    assert_eq!(close(fd), 0);
}
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let fd = opened("ul-expect", 0);
    let mut expected = FsInfo::default();
    let bytes =
        unsafe { core::slice::from_raw_parts_mut(&mut expected as *mut FsInfo as *mut u8, 112) };
    assert_eq!(read(fd, bytes), 112);
    assert_eq!(read(fd, &mut [0]), 0);
    assert_eq!(close(fd), 0);
    absent("ul-ghost");
    content("ul-keep", b"keep-content");
    content("ul-reborn", b"new-content");
    let actual = stats();
    same_disk(expected, actual);
    assert_eq!(actual.unlinked_files, 0);
    assert_eq!(actual.open_descriptions, 0);
    assert_eq!(actual.open_file_fds, 0);
    assert_eq!(actual.block_size, expected.block_size);
    assert_eq!(actual.data_blocks, expected.data_blocks);
    assert_eq!(actual.inodes, expected.inodes);
    assert_eq!(actual.quota_bytes, expected.quota_bytes);
    assert_eq!(actual.file_limit_bytes, expected.file_limit_bytes);
    line(format_args!("USER unlinkverify actual free_blocks={} free_inodes={} visible={} logical={} unlinked=0 opens=0 fds=0 ghost=-2 keep=keep-content reborn=new-content\n",actual.free_data_blocks,actual.free_inodes,actual.visible_files,actual.logical_bytes));
    0
}
