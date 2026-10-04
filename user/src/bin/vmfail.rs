#![no_std]
#![no_main]
use mini_user::{vm_support::*, *};
#[path = "../vm_boundary.rs"]
mod boundary;
fn control(kind: usize, point: usize) -> isize {
    syscall(1100, [kind, point, 0])
}
fn fired(attempts: usize) {
    assert_eq!(control(12, 0), attempts as isize);
    assert_eq!(control(13, 0), 1);
    assert_eq!(control(14, 0), 0);
}
fn open_data() {
    assert_eq!(open("vm-fail", 0), 3);
}
fn snapshot() -> (usize, usize, usize, usize) {
    let m = memory();
    let v = vmstat();
    (m.frames, m.used, v.heap_resident_pages, v.shared_pages)
}
fn cross(base: usize, parent: usize, cow: bool) {
    open_data();
    let c = fork();
    assert!(c >= 0);
    if c == 0 {
        waiting(parent);
        // Warm all observation/control stack writes before the measured window.
        let before = snapshot();
        assert_eq!(control(18, 1), 0);
        assert_eq!(syscall(READ, [3, base + PAGE - 3, 6]), ENOMEM);
        fired(2);
        assert_eq!(snapshot(), before);
        println!(
            "USER vmfail cross={} point=1 attempts=2 rollback=exact offset=retained",
            if cow { "cow" } else { "lazy" }
        );
        assert_eq!(syscall(READ, [3, base + PAGE - 3, 6]), 6);
        for (i, b) in b"abcdef".iter().enumerate() {
            assert_eq!(unsafe { byte(base + PAGE - 3 + i) }, *b);
        }
        assert_eq!(close(3), 0);
        return_child(40);
    }
    reap(c, 40);
    assert_eq!(close(3), 0);
    if cow {
        assert_eq!(unsafe { byte(base + PAGE - 3) }, 77);
    } else {
        assert_eq!(vmstat().heap_resident_pages, 0);
    }
}
fn return_child(status: i32) -> ! {
    exit(status)
}
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let fd = open("vm-fail", 512 | 1024 | 2);
    assert_eq!(fd, 3);
    assert_eq!(write(3, b"abcdef"), 6);
    assert_eq!(close(3), 0);
    let parent = getpid() as usize;
    let base = sbrk((2 * PAGE) as isize) as usize;
    boundary::run(base, parent);
    cross(base, parent, false);
    open_data();
    let c = fork();
    assert!(c >= 0);
    if c == 0 {
        waiting(parent);
        assert_eq!(brk(0x201000), 0x201000);
        let before = snapshot();
        assert_eq!(control(18, 2), 0);
        assert_eq!(syscall(READ, [3, 0x200000 - 3, 6]), ENOMEM);
        fired(3);
        assert_eq!(snapshot(), before);
        assert_eq!(syscall(READ, [3, 0x200000 - 3, 6]), 6);
        assert_eq!(unsafe { byte(0x200000 - 3) }, b'a');
        println!(
            "USER vmfail table point=2 attempts=3 rollback=exact offset=retained recovery=abcdef"
        );
        return 40;
    }
    reap(c, 40);
    assert_eq!(close(3), 0);
    unsafe {
        put(base + PAGE - 3, 77);
        put(base + PAGE, 78);
    }
    cross(base, parent, true);
    let status_at = base + PAGE - 2;
    for i in 0..4 {
        unsafe {
            put(status_at + i, 90);
        }
    }
    let victim = fork();
    assert!(victim >= 0);
    if victim == 0 {
        return 45;
    }
    let mut zombie = false;
    for _ in 0..64 {
        let mut t = [TaskInfo::default(); 8];
        let n = syscall(TASKINFO, [0, t.as_mut_ptr() as usize, 8]);
        assert!(n > 0);
        if t[..n as usize]
            .iter()
            .any(|t| t.pid == victim as usize && t.state == TASK_ZOMBIE)
        {
            zombie = true;
            break;
        }
        yield_now();
    }
    assert!(zombie);
    let holder = fork();
    assert!(holder >= 0);
    if holder == 0 {
        waiting(parent);
        for i in 0..4 {
            assert_eq!(unsafe { byte(status_at + i) }, 90);
        }
        return 47;
    }
    let before = snapshot();
    assert_eq!(control(18, 1), 0);
    assert_eq!(syscall(WAITPID, [victim as usize, status_at, 0]), ENOMEM);
    fired(2);
    assert_eq!(snapshot(), before);
    assert_eq!(syscall(WAITPID, [victim as usize, status_at, 0]), victim);
    assert_eq!(unsafe { byte(status_at) }, 45);
    reap(holder, 47);
    println!("USER vmfail wait point=1 attempts=2 rollback=exact zombie=retained status=45 peer=90 recovery=47");
    unsafe {
        put(base + PAGE - 3, 77);
    }
    // Measure COW fork's table-only allocation count, then exhaust every point.
    assert_eq!(control(10, usize::MAX), 0);
    let c = fork();
    assert!(c > 0 || c == 0);
    if c == 0 {
        return 41;
    }
    let attempts = control(12, 0) as usize;
    assert_eq!(control(13, 0), 0);
    reap(c, 41);
    assert!(attempts > 0 && attempts < 32);
    let _ = snapshot();
    for point in 0..attempts {
        let before = snapshot();
        assert_eq!(control(10, point), 0);
        assert_eq!(fork(), ENOMEM);
        fired(point + 1);
        assert_eq!(snapshot(), before);
        assert_eq!(unsafe { byte(base + PAGE - 3) }, 77);
        let c = fork();
        assert!(c >= 0);
        if c == 0 {
            assert_eq!(unsafe { byte(base + PAGE - 3) }, 77);
            return 42;
        }
        reap(c, 42);
        println!(
            "USER vmfail fork point={} attempts={} rollback=exact recovery=42",
            point, attempts
        );
    }
    // User faults have an owner-specific window and a different error contract.
    for lazy in [false, true] {
        let c = fork();
        assert!(c >= 0);
        if c == 0 {
            waiting(parent);
            if lazy {
                assert_eq!(brk(base), base as isize);
                assert_eq!(sbrk((2 * PAGE) as isize), base as isize);
            }
            let _ = snapshot();
            assert_eq!(control(19, 0), 0);
            unsafe {
                put(base, 88);
            }
            panic!("user fault injection did not fire");
        }
        reap(c, -12);
        fired(1);
        assert_eq!(unsafe { byte(base + PAGE - 3) }, 77);
        let c = fork();
        assert!(c >= 0);
        if c == 0 {
            unsafe {
                put(base, 89);
                assert_eq!(byte(base), 89);
            }
            return 43;
        }
        reap(c, 43);
        println!(
            "USER vmfail user={} point=0 attempts=1 exit=-12 recovery=43",
            if lazy { "lazy" } else { "cow" }
        );
    }
    assert_eq!(brk(base), base as isize);
    println!("USER vmfail complete");
    0
}
