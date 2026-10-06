#![no_std]
#![no_main]
use mini_user::*;
#[path = "../directory_test_support.rs"]
mod support;
use support::*;
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let f = opened("tree/expect", 0);
    let mut expected = FsInfo::default();
    let bytes =
        unsafe { core::slice::from_raw_parts_mut(&mut expected as *mut FsInfo as *mut u8, 112) };
    assert_eq!(read(f, bytes), 112);
    assert_eq!(close(f), 0);
    assert_eq!(open("tree/gone", 0), ENOENT);
    content("tree/sub/data", b"persistent-content");
    assert_eq!(dc("tree/sub"), 0);
    cwd("/tree/sub");
    let child = current();
    assert_eq!(dc(".."), 0);
    let parent = current();
    cwd("/tree");
    assert_eq!(parent, identity("/tree"));
    let s = stats();
    same_disk(expected, s);
    assert_eq!(s.unlinked_files, 0);
    assert_eq!(s.open_file_fds, 0);
    assert_eq!(s.open_descriptions, 0);
    line(format_args!("USER directorypersist stage=read parent={} child={} free_blocks={} free_inodes={} visible={} logical={} content=persistent-content gone=-2\n",parent,child,s.free_data_blocks,s.free_inodes,s.visible_files,s.logical_bytes));
    0
}
