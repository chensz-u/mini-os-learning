#![no_std]
#![no_main]
use mini_user::{vm_support::*, *};
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let base = sbrk((3 * PAGE) as isize) as usize;
    assert!(base < isize::MAX as usize);
    unsafe {
        put(base, 41);
        put(base + PAGE, 51);
        put(base + 2 * PAGE, 61);
    }
    let parent = getpid() as usize;
    let before = vmstat();
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        waiting(parent);
        assert_eq!(unsafe { byte(base + PAGE) }, 51);
        let warm = vmstat();
        unsafe {
            put(base, 42);
            put(base, 43);
        }
        assert_eq!(unsafe { byte(base + PAGE) }, 51);
        let after = vmstat();
        println!(
            "cowdemo child: page0=43 page1=51 copies={} mode={}",
            after.process_cow_copies - warm.process_cow_copies,
            after.fork_mode
        );
        if after.fork_mode == 0 {
            assert_eq!(after.process_cow_copies - warm.process_cow_copies, 1);
        }
        return 31;
    }
    unsafe {
        put(base + PAGE, 52);
    }
    reap(child, 31);
    assert_eq!(unsafe { byte(base) }, 41);
    assert_eq!(unsafe { byte(base + PAGE) }, 52);
    let after = vmstat();
    println!(
        "cowdemo parent: page0=41 page1=52 reserved={} resident={} fork_bytes={} copies={}",
        after.heap_reserved_pages,
        after.heap_resident_pages,
        after.eager_bytes - before.eager_bytes,
        after.cow_copies - before.cow_copies
    );
    assert_eq!(brk(base), base as isize);
    println!("USER cowdemo isolation=both-directions exit=31 released=3");
    0
}
