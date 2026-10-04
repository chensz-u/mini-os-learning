#![no_std]
#![no_main]
use mini_user::{vm_support::*, *};
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let base = brk(0) as usize;
    let warm = vmstat();
    assert_eq!(sbrk((4 * PAGE) as isize), base as isize);
    let reserved = vmstat();
    assert_eq!(reserved.heap_resident_pages, 0);
    assert_eq!(reserved.global_data_frames, warm.global_data_frames);
    println!(
        "heapdemo reserved: virtual_pages={} resident_pages={} break={:#x}",
        reserved.heap_reserved_pages, reserved.heap_resident_pages, reserved.brk
    );
    for i in 0..4 {
        unsafe {
            assert_eq!(byte(base + i * PAGE), 0);
            put(base + i * PAGE, (i + 1) as u8);
        }
    }
    assert_eq!(vmstat().heap_resident_pages, 4);
    let parent = getpid() as usize;
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        waiting(parent);
        assert_eq!(brk(0), (base + 4 * PAGE) as isize);
        for i in 0..4 {
            assert_eq!(unsafe { byte(base + i * PAGE) }, (i + 1) as u8);
        }
        unsafe {
            put(base, 99);
        }
        assert_eq!(brk(base + PAGE), (base + PAGE) as isize);
        assert_eq!(unsafe { byte(base) }, 99);
        return 32;
    }
    reap(child, 32);
    assert_eq!(brk(0), (base + 4 * PAGE) as isize);
    assert_eq!(unsafe { byte(base) }, 1);
    assert_eq!(brk(base), base as isize);
    assert_eq!(vmstat().heap_resident_pages, 0);
    assert_eq!(sbrk((4 * PAGE) as isize), base as isize);
    for i in 0..4 {
        assert_eq!(unsafe { byte(base + i * PAGE) }, 0);
    }
    let info = vmstat();
    assert_eq!(brk(info.heap_limit + 1), EINVAL);
    assert_eq!(brk(base - 1), EINVAL);
    assert_eq!(sbrk(isize::MAX), EINVAL);
    assert_eq!(sbrk(isize::MIN), EINVAL);
    assert_eq!(brk(base), base as isize);
    println!("USER heapdemo lazy=4 zero=4 isolated=1 shrink=4 regrow-zero=4 bounds=4");
    0
}
