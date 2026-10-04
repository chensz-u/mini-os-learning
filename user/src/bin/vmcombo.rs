#![no_std]
#![no_main]
use mini_user::{vm_support::*, *};
fn cycle() {
    let root = getpid() as usize;
    let worker = fork();
    assert!(worker >= 0);
    if worker == 0 {
        waiting(root);
        let base = sbrk((4 * PAGE) as isize) as usize;
        unsafe {
            put(base, 77);
            put(base + PAGE, 78);
        }
        assert_eq!(vmstat().heap_resident_pages, 2);
        let parent = getpid() as usize;
        assert_eq!(open("vm-combo", 0), 3);
        let child = fork();
        assert!(child >= 0);
        if child == 0 {
            waiting(parent);
            assert_eq!(brk(0), (base + 4 * PAGE) as isize);
            assert_eq!(syscall(READ, [3, base + PAGE - 3, 6]), 6);
            for (i, b) in b"abcdef".iter().enumerate() {
                assert_eq!(unsafe { byte(base + PAGE - 3 + i) }, *b);
            }
            assert_eq!(exec("missing-combo"), ENOENT);
            assert_eq!(brk(0), (base + 4 * PAGE) as isize);
            panic!("combo exec returned {}", exec("vm_exec_check"));
        }
        assert_eq!(brk(base + PAGE), (base + PAGE) as isize);
        reap(child, 73);
        assert_eq!(unsafe { byte(base) }, 77);
        assert_eq!(brk(0), (base + PAGE) as isize);
        // Exec kept the shared fd; the grandchild consumed all six bytes.
        let mut byte = [99];
        assert_eq!(read(3, &mut byte), 0);
        assert_eq!(close(3), 0);
        assert_eq!(brk(base), base as isize);
        exit(44);
    }
    reap(worker, 44);
}
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    assert_eq!(open("vm-combo", 512 | 1024 | 2), 3);
    assert_eq!(write(3, b"abcdef"), 6);
    assert_eq!(close(3), 0);
    // One real full cycle warms program and data block caches before measuring.
    cycle();
    let baseline = memory();
    println!(
        "USER vmcombo baseline frames={} heap={}",
        baseline.frames, baseline.used
    );
    for round in 0..8 {
        cycle();
        let after = memory();
        assert_eq!(after.frames, baseline.frames);
        assert_eq!(after.used, baseline.used);
        let mut entries = [TaskInfo::default(); 8];
        assert_eq!(syscall(TASKINFO, [0, entries.as_mut_ptr() as usize, 8]), 1);
        println!("USER vmcombo round={} data=abcdef exit=73,44 fd=eof slots=1 frames={} heap={} restored=exact", round, after.frames, after.used);
    }
    println!("USER vmcombo rounds=8 complete");
    0
}
