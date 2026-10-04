use mini_user::*;
fn control(kind: usize, value: usize) -> isize {
    syscall(1100, [kind, value, 0])
}
fn arm(op: &str, point: usize) {
    assert_eq!(control(if op == "fork" { 10 } else { 11 }, point), 0);
}
fn report(op: &str, attempts: usize, fired: bool) {
    assert_eq!(control(12, 0), attempts as isize);
    assert_eq!(control(13, 0), fired as isize);
    assert_eq!(control(14, 0), 0);
    assert_eq!(control(15, 0), getpid());
    assert_eq!(control(16, 0), if op == "fork" { 1 } else { 2 });
}
fn info() -> MemoryInfo {
    let mut m = MemoryInfo::default();
    assert_eq!(syscall(MEMINFO, [&mut m as *mut _ as usize, 0, 0]), 0);
    m
}
fn tasks() -> ([TaskInfo; 8], usize) {
    let mut t = [TaskInfo::default(); 8];
    let n = syscall(TASKINFO, [0, t.as_mut_ptr() as usize, 8]);
    assert!(n > 0 && n <= 8);
    (t, n as usize)
}
fn same(m: MemoryInfo, old: ([TaskInfo; 8], usize)) {
    let now = info();
    assert_eq!(now.frames, m.frames);
    assert_eq!(now.used, m.used);
    let (t, n) = tasks();
    assert_eq!(n, old.1);
    for a in &old.0[..old.1] {
        assert!(t[..n]
            .iter()
            .any(|b| a.pid == b.pid && a.parent == b.parent && a.name == b.name));
    }
}
fn wait_parent(parent: usize) {
    for _ in 0..64 {
        let (t, n) = tasks();
        if t[..n]
            .iter()
            .any(|a| a.pid == parent && a.state == TASK_WAITING)
        {
            return;
        }
        yield_now();
    }
    panic!("rollback child parent not Waiting within64 polls");
}
fn reap(child: isize) {
    let mut code = 0;
    assert_eq!(waitpid(child as usize, &mut code), child);
    assert_eq!(code, 73);
    assert_eq!(waitpid(child as usize, &mut code), ECHILD);
}
fn byte(fd: usize, value: u8) {
    let mut b = [0];
    assert_eq!(read(fd, &mut b), 1);
    assert_eq!(b[0], value);
}
fn memory(value: usize) {
    for (i, p) in markers().iter().enumerate() {
        assert_eq!(unsafe { p.read_volatile() }, value + i);
    }
}
fn set_memory(value: usize) {
    for (i, p) in markers().iter().enumerate() {
        unsafe { p.write_volatile(value + i) };
    }
}
fn recovery(op: &str, repeat: usize, point: usize, n: usize) {
    println!("USER rollback recovery config={} op={} pass={} point={} attempts={} fired=0 active=0 memory=ok fd=ok child=73 status=74", CONFIG, op, repeat, point, n);
}
#[no_mangle]
pub extern "C" fn main(argc: usize, argv: usize) -> i32 {
    let get = |i| unsafe { arg(i, argc, argv).unwrap() };
    if get(1) == "check" {
        let n: usize = get(2).parse().unwrap();
        let child: isize = get(3).parse().unwrap();
        let repeat: usize = get(4).parse().unwrap();
        let point: usize = get(5).parse().unwrap();
        let sample = get(6) == "1";
        let actual = control(12, 0) as usize;
        report("exec", if sample { actual } else { n }, false);
        // A fresh image takes the check branch, preserving fd3 and its cursor.
        for p in markers() {
            assert_eq!(unsafe { p.read_volatile() }, 0);
        }
        byte(3, b'c');
        assert_eq!(write(3, b"X"), EBADF);
        reap(child);
        byte(3, b'e'); // Child consumed d through the shared open file.
        assert_eq!(close(3), 0);
        if sample {
            assert!((1..=256).contains(&actual));
            return actual as i32 + 100;
        }
        recovery("exec", repeat, point, n);
        return 74;
    }
    let op = get(1);
    let point_value: isize = get(2).parse().unwrap();
    let sample = point_value == -1;
    let point = if sample {
        usize::MAX
    } else {
        point_value as usize
    };
    let n: usize = get(3).parse().unwrap();
    let repeat: usize = get(4).parse().unwrap();
    let fd = open("rollback-data.txt", 0);
    assert_eq!(fd, 3);
    byte(3, b'a');
    assert_eq!(write(3, b"X"), EBADF);
    set_memory(101);
    let mut stack_marker = 0x12345678usize;
    unsafe { core::ptr::addr_of_mut!(stack_marker).write_volatile(0x12345678) };
    let parent = getpid() as usize;
    let mut live_child = -1;
    if op == "exec" {
        live_child = fork();
        assert!(live_child >= 0);
        if live_child == 0 {
            wait_parent(parent);
            byte(3, b'd');
            return 73;
        }
    }
    let before = info();
    let old = tasks();
    assert_eq!(old.1, if op == "fork" { 2 } else { 3 });
    // The success branch is also the measured path and the N boundary test.
    let mut command = [0u8; 128];
    let program = if CONFIG == "small" {
        "rollback_small"
    } else {
        "rollback_large"
    };
    use core::fmt::Write;
    struct Text<'a>(&'a mut [u8], usize);
    impl core::fmt::Write for Text<'_> {
        fn write_str(&mut self, s: &str) -> core::fmt::Result {
            let end = self.1 + s.len();
            self.0[self.1..end].copy_from_slice(s.as_bytes());
            self.1 = end;
            Ok(())
        }
    }
    let mut text = Text(&mut command, 0);
    write!(
        &mut text,
        "{} check {} {} {} {} {}",
        program, n, live_child, repeat, point, sample as usize
    )
    .unwrap();
    let command = core::str::from_utf8(&text.0[..text.1]).unwrap();
    if !sample && point < n {
        arm(op, point);
        assert_eq!(if op == "fork" { fork() } else { exec(command) }, ENOMEM);
        report(op, point + 1, true);
        memory(101);
        assert_eq!(
            unsafe { core::ptr::addr_of!(stack_marker).read_volatile() },
            0x12345678
        );
        same(before, old);
        byte(3, b'b');
        assert_eq!(write(3, b"X"), EBADF);
        let after = info();
        println!("USER rollback fail config={} op={} pass={} point={} attempts={} fired=1 active=0 ret=-12 before_frames={} before_heap={} before_tasks={} frames={} heap={} tasks={} memory=ok fd=ok relations=ok", CONFIG, op, repeat, point, point+1, before.frames, before.used, old.1, after.frames, after.used, tasks().1);
    } else {
        byte(3, b'b');
    }
    arm(
        op,
        if sample || point < n {
            usize::MAX
        } else {
            point
        },
    );
    if op == "exec" {
        let result = exec(command);
        panic!("rollback success exec unexpectedly returned {}", result);
    }
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        memory(101);
        set_memory(201);
        memory(201);
        unsafe { core::ptr::addr_of_mut!(stack_marker).write_volatile(0x87654321) };
        wait_parent(parent);
        byte(3, b'c');
        assert_eq!(write(3, b"X"), EBADF);
        return 73;
    }
    let actual = control(12, 0) as usize;
    report(op, if sample { actual } else { n }, false);
    reap(child);
    memory(101);
    assert_eq!(
        unsafe { core::ptr::addr_of!(stack_marker).read_volatile() },
        0x12345678
    );
    byte(3, b'd');
    same(before, old);
    assert_eq!(close(3), 0);
    if sample {
        assert!((1..=256).contains(&actual));
        actual as i32 + 100
    } else {
        recovery(op, repeat, point, n);
        74
    }
}
