//! T21-only source, not linked into normal programs.
use mini_user::{vm_support::*, *};
fn ctl(kind: usize, value: usize) -> isize {
    syscall(1100, [kind, value, 0])
}
fn state() -> (
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
) {
    let m = memory();
    let v = vmstat();
    (
        m.frames,
        m.used,
        v.global_data_frames,
        v.global_table_frames,
        v.resident_pages,
        v.shared_pages,
        v.cow_pages,
        v.brk,
        v.heap_resident_pages,
    )
}
fn missing(at: usize) {
    assert_eq!(ctl(30, at), 1);
    assert_eq!(ctl(30, at + 3), 1);
}
fn resources(
    phase: &str,
    before: (
        usize,
        usize,
        usize,
        usize,
        usize,
        usize,
        usize,
        usize,
        usize,
    ),
    after: (
        usize,
        usize,
        usize,
        usize,
        usize,
        usize,
        usize,
        usize,
        usize,
    ),
) {
    println!(
        "USER boundary resources phase={} before={:?} after={:?}",
        phase, before, after
    );
}
pub fn run(base: usize, parent: usize) {
    let at = 0x400000 - 3;
    let measured = fork();
    assert!(measured >= 0);
    if measured == 0 {
        waiting(parent);
        assert_eq!(brk(0x401000), 0x401000);
        assert_eq!(open("vm-fail", 0), 3);
        missing(at);
        assert_eq!(ctl(18, usize::MAX), 0);
        assert_eq!(syscall(READ, [3, at, 6]), 6);
        let frames = ctl(12, 0);
        let installed = ctl(23, 0);
        assert!(frames >= 4 && installed == 2);
        assert_eq!(ctl(13, 0), 0);
        assert_eq!(ctl(24, 0), 0);
        assert_eq!(ctl(14, 0), 0);
        println!("USER boundary measure phase=undo frames={} meta={} installed={} undone=0 fired=0 active=0", frames, ctl(21, 0), installed);
        exit(frames as i32);
    }
    let mut attempts = 0;
    assert_eq!(waitpid(measured as usize, &mut attempts), measured);
    assert!(attempts >= 4 && attempts < 16);
    let point = attempts as usize - 1;
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        waiting(parent);
        assert_eq!(brk(0x401000), 0x401000);
        assert_eq!(open("vm-fail", 0), 3);
        missing(at);
        resources("warm", state(), state());
        let before = state();
        println!("USER boundary begin phase=undo branches=1,1");
        assert_eq!(ctl(18, point), 0);
        assert_eq!(syscall(READ, [3, at, 6]), ENOMEM);
        assert_eq!(ctl(12, 0), attempts as isize);
        assert_eq!(ctl(13, 0), 1);
        assert_eq!(ctl(23, 0), 1);
        assert_eq!(ctl(24, 0), 1);
        assert_eq!(ctl(14, 0), 0);
        assert_eq!(state(), before);
        missing(at);
        resources("undo", before, state());
        assert_eq!(unsafe { byte(base) }, 0); // existing lazy reservation, read after comparison
        println!("USER boundary rollback phase=undo point={} frames={} meta=2 installed=1 undone=1 fired=1 active=0 branches=1,1 exact=1", point, attempts);
        // The original space is reused; no exec, no reconstruction.
        assert_eq!(ctl(18, usize::MAX), 0);
        assert_eq!(syscall(READ, [3, at, 6]), 6);
        assert_eq!(ctl(23, 0), 2);
        assert_eq!(ctl(24, 0), 0);
        for (i, b) in b"abcdef".iter().enumerate() {
            assert_eq!(unsafe { byte(at + i) }, *b);
        }
        assert_eq!(ctl(30, at), 0);
        assert_eq!(ctl(30, at + 3), 0);
        assert_eq!(close(3), 0);
        assert_eq!(open("vm-fail", 0), 3);
        let before = state();
        assert_eq!(ctl(18, usize::MAX), 0);
        assert_eq!(syscall(READ, [3, at, 6]), 6);
        assert_eq!(ctl(12, 0), 0);
        assert_eq!(ctl(23, 0), 0);
        assert_eq!(state(), before);
        println!(
            "USER boundary retry phase=undo data=abcdef installed=2 reused=0 exact=1 active=0"
        );
        exit(60);
    }
    reap(child, 60);
    for (phase, cow, point) in [
        ("meta-lazy", false, 0),
        ("meta-cow", true, 0),
        ("meta-lazy-cross", false, 1),
        ("meta-cow-cross", true, 1),
    ] {
        assert_eq!(brk(base), base as isize);
        assert_eq!(sbrk((2 * PAGE) as isize), base as isize);
        if cow {
            unsafe {
                put(base, 77);
                put(base + PAGE, 78);
            }
        }
        let child = fork();
        assert!(child >= 0);
        if child == 0 {
            waiting(parent);
            assert_eq!(open("vm-fail", 0), 3);
            let at = if point == 0 { base } else { base + PAGE - 3 };
            let len = if point == 0 { 1 } else { 6 };
            resources("warm", state(), state());
            let before = state();
            println!("USER boundary begin phase={} point={}", phase, point);
            assert_eq!(ctl(20, point), 0);
            assert_eq!(syscall(READ, [3, at, len]), ENOMEM);
            assert_eq!(ctl(21, 0), point as isize + 1);
            assert_eq!(ctl(12, 0), point as isize + 1);
            assert_eq!(ctl(13, 0), 1);
            assert_eq!(ctl(14, 0), 0);
            assert_eq!(state(), before);
            resources(phase, before, state());
            println!("USER boundary rollback phase={} point={} frames={} meta={} installed=0 undone=0 fired=1 active=0 exact=1", phase, point, point+1, point+1);
            assert_eq!(syscall(READ, [3, at, len]), len as isize);
            for (i, b) in b"abcdef"[..len].iter().enumerate() {
                assert_eq!(unsafe { byte(at + i) }, *b);
            }

            assert_eq!(close(3), 0);
            println!(
                "USER boundary retry phase={} data={} offset=retained active=0",
                phase,
                if len == 1 { "a" } else { "abcdef" }
            );
            exit(62);
        }
        reap(child, 62);
        if cow {
            assert_eq!(unsafe { byte(base) }, 77);
            assert_eq!(unsafe { byte(base + PAGE) }, 78);
        }
    }
    assert_eq!(brk(base), base as isize);
    assert_eq!(sbrk((2 * PAGE) as isize), base as isize);
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        waiting(parent);
        assert_eq!(ctl(20, 0), 0);
        exit(63);
    }
    reap(child, 63);
    assert_eq!(ctl(14, 0), 0);
    assert_eq!(ctl(18, usize::MAX), 0);
    // Prove a cancelled owner cannot stop the next operation window.
    assert_eq!(syscall(WRITE, [1, base, 0]), 0);
    assert_eq!(ctl(14, 0), 0);
    println!("USER boundary exit-window cancelled=1 recovery=0");
}
