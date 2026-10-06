#![no_std]
#![no_main]
use mini_user::*;
#[path = "../unlink_test_support.rs"]
mod support;
use support::*;

fn basic() {
    let base = stats();
    assert_eq!(unlink("ul-absent"), ENOENT);
    // Unified path ABI: missing intermediate directory, directory target and
    // component overflow have distinct errors; none may mutate disk state.
    for (name, error) in [
        ("", EINVAL),
        ("bad@name", EINVAL),
        ("a/b", ENOENT),
        (".", EISDIR),
        ("abcdefghijklmnopqrstuvwxyz12", ENAMETOOLONG),
    ] {
        assert_eq!(unlink(name), error);
    }
    assert_eq!(syscall(UNLINK, [usize::MAX, 1, 0]), EFAULT);
    assert_eq!(syscall(UNLINK, [usize::MAX, 28, 0]), EFAULT);
    assert_eq!(syscall(UNLINK, [usize::MAX, 256, 0]), ENAMETOOLONG);
    let mut s = FsInfo::default();
    let p = &mut s as *mut _ as usize;
    assert_eq!(syscall(STATFS, [p, 111, 1]), EINVAL);
    assert_eq!(syscall(STATFS, [p, 112, 2]), EINVAL);
    assert_eq!(syscall(STATFS, [usize::MAX, 112, 1]), EFAULT);
    for bytes in [&b""[..], &b"abc"[..]] {
        let fd = create("ul-basic", bytes);
        assert_eq!(close(fd), 0);
        assert_eq!(unlink("ul-basic"), 0);
        absent("ul-basic");
    }
    restored(base);
    event("basic", 0, 0, 0);
}
fn held() {
    let base = stats();
    let reclaimed = probe(4, 0);
    let fd = create("ul-old", b"abcdef");
    assert_eq!(close(fd), 0);
    let first = opened("ul-old", 0);
    let second = opened("ul-old", OPEN_READ_WRITE);
    let id = probe(0, first);
    assert_eq!(probe(0, second), id);
    assert_eq!(probe(2, first), 2);
    event("held-independent", id, probe(1, first), probe(2, first));
    assert_eq!(dup2(first, 10), 10);
    assert_eq!(probe(1, first), 2);
    assert_eq!(unlink("ul-old"), 0);
    absent("ul-old");
    assert_eq!(probe(3, first), 1);
    assert_eq!(stats().logical_bytes, base.logical_bytes + 6);
    assert_eq!(probe(4, 0), reclaimed);
    event("held", id, probe(1, first), probe(2, first));
    byte(first, b'a');
    byte(10, b'b');
    byte(second, b'a');
    assert_eq!(write(first, b"!"), EBADF);
    assert_eq!(write(second, b"Z"), 1);
    let new = create("ul-old", b"new");
    let new_id = probe(0, new);
    assert_ne!(new_id, id);
    assert_eq!(close(new), 0);
    let check = opened("ul-old", 0);
    byte(check, b'n');
    assert_eq!(close(check), 0);
    let old = opened("ul-old", OPEN_APPEND | OPEN_WRITE_ONLY);
    assert_eq!(write(old, b"!"), 1);
    assert_eq!(close(old), 0);
    // A fork inherits the two descriptors sharing first's offset, plus second.
    let parent = getpid() as usize;
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        waiting(parent);
        byte(10, b'c');
        assert_eq!(write(first, b"!"), EBADF);
        exit(61);
    }
    assert_eq!(probe(1, first), 4);
    assert_eq!(probe(2, first), 2);
    event("held-fork", id, probe(1, first), probe(2, first));
    reap(child, 61);
    byte(first, b'd');
    event("replacement", new_id, probe(1, first), probe(2, first));
    assert_eq!(close(first), 0);
    assert_eq!(close(second), 0);
    assert_eq!(probe(2, 10), 1);
    assert_eq!(probe(4, 0), reclaimed);
    event("close-one", id, probe(1, 10), probe(2, 10));
    assert_eq!(close(10), 0);
    assert_eq!(probe(4, 0), reclaimed + 1);
    event("last-close", id, 0, 0);
    assert_eq!(unlink("ul-old"), 0);
    restored(base);
}
fn process(kind: &str, status: i32) {
    let base = stats();
    let r = probe(4, 0);
    let fd = create("ul-process", b"abcdef");
    assert_eq!(close(fd), 0);
    let fd = opened("ul-process", 0);
    assert_eq!(fd, 3);
    let id = probe(0, fd);
    byte(fd, b'a');
    assert_eq!(unlink("ul-process"), 0);
    let parent = getpid() as usize;
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        waiting(parent);
        assert_eq!(probe(0, fd), id);
        match kind {
            "exec-success" => {
                let error = exec("unlink_exec");
                panic!("exec {}", error);
            }
            "fault-exit" => {
                unsafe {
                    core::arch::asm!("ld zero, 0(zero)");
                }
                panic!("fault returned");
            }
            "exec-failed" => {
                assert_eq!(exec("ul-missing-program"), ENOENT);
                byte(fd, b'b');
                assert_eq!(write(fd, b"!"), EBADF);
                exit(status);
            }
            _ => {
                byte(fd, b'b');
                exit(status);
            }
        }
    }
    line(format_args!(
        "USER unlink process stage={} parent={} child={} inode={} status={}\n",
        kind, parent, child, id, status
    ));
    event("process-held", id, probe(1, fd), probe(2, fd));
    assert_eq!(close(fd), 0);
    reap(child, status);
    restored(base);
    assert_eq!(probe(4, 0), r + 1);
    event(kind, id, 0, 0);
}
fn overwrite() {
    let base = stats();
    let a = create("ul-a", b"a");
    let b = create("ul-b", b"b");
    let id = probe(0, b);
    let r = probe(4, 0);
    assert_eq!(unlink("ul-b"), 0);
    assert_eq!(dup2(a, b), b as isize);
    assert_eq!(probe(4, 0), r + 1);
    assert_eq!(close(a), 0);
    assert_eq!(close(b), 0);
    assert_eq!(unlink("ul-a"), 0);
    restored(base);
    event("overwrite", id, 0, 0);
}
fn orphan() {
    let base = stats();
    let r = probe(4, 0);
    let fd = create("ul-orphan", b"xy");
    assert_eq!(close(fd), 0);
    let fd = opened("ul-orphan", 0);
    let id = probe(0, fd);
    assert_eq!(unlink("ul-orphan"), 0);
    let supervisor = getpid() as usize;
    let middle = fork();
    assert!(middle >= 0);
    if middle == 0 {
        waiting(supervisor);
        let child = fork();
        assert!(child >= 0);
        if child > 0 {
            exit(65);
        }
        let own = getpid() as usize;
        let mut orphan = false;
        for _ in 0..128 {
            let (t, n) = tasks();
            if t[..n].iter().any(|t| t.pid == own && t.parent == 0) {
                orphan = true;
                break;
            }
            yield_now();
        }
        assert!(orphan);
        assert_eq!(probe(0, fd), id);
        assert_eq!(stats().logical_bytes, base.logical_bytes + 2);
        byte(fd, b'x');
        event("orphan-held", id, probe(1, fd), probe(2, fd));
        exit(66);
    }
    assert_eq!(close(fd), 0);
    reap(middle, 65);
    let mut alone = false;
    for _ in 0..128 {
        if tasks().1 == 1 {
            alone = true;
            break;
        }
        yield_now();
    }
    assert!(alone);
    restored(base);
    assert_eq!(probe(4, 0), r + 1);
    event("orphan", id, 0, 0);
}
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    // Prewarm the reusable directory slot before exact bitmap baselines.
    let fd = create("ul-warm", b"x");
    close(fd);
    let fd = create("ul-warm2", b"x");
    close(fd);
    assert_eq!(unlink("ul-warm"), 0);
    assert_eq!(unlink("ul-warm2"), 0);
    basic();
    held();
    process("normal-exit", 62);
    process("fault-exit", -11);
    process("exec-failed", 63);
    process("exec-success", 64);
    overwrite();
    orphan();
    commands();
    line(format_args!("USER unlink complete groups=ABC\n"));
    0
}
