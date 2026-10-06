#![no_std]
#![no_main]
use mini_user::*;
#[path = "../directory_test_support.rs"]
mod support;
use support::*;
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let old = open("/tree/expect", 0);
    if old >= 0 {
        close(old as usize);
        let r = exec("directoryverify");
        panic!("verify exec {}", r);
    }
    assert_eq!(old, ENOENT);
    assert_eq!(dm("tree"), 0);
    assert_eq!(dm("tree/sub"), 0);
    assert_eq!(dm("tree/gone"), 0);
    let f = create("tree/sub/data", b"persistent-content");
    assert_eq!(close(f), 0);
    assert_eq!(dr("tree/gone"), 0);
    let f = create("tree/expect", &[0; 112]);
    assert_eq!(close(f), 0);
    let s = stats();
    let f = opened("tree/expect", OPEN_WRITE_ONLY);
    let bytes = unsafe { core::slice::from_raw_parts(&s as *const FsInfo as *const u8, 112) };
    assert_eq!(write(f, bytes), 112);
    assert_eq!(close(f), 0);
    assert_eq!(dc("tree/sub"), 0);
    cwd("/tree/sub");
    let child = current();
    assert_eq!(dc(".."), 0);
    let parent = current();
    line(format_args!("USER directorypersist stage=write parent={} child={} free_blocks={} free_inodes={} visible={} logical={} content=persistent-content gone=-2\n",parent,child,s.free_data_blocks,s.free_inodes,s.visible_files,s.logical_bytes));
    syscall(SHUTDOWN, [0; 3]);
    panic!("shutdown returned")
}
