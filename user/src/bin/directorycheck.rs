#![no_std]
#![no_main]
use mini_user::*;
#[path = "../directory_test_support.rs"]
mod support;
use support::*;
fn enumeration() {
    let sentinel = Entry {
        name: [0xa5; 32],
        kind: 0xa5,
        size: 0xa5,
    };
    let mut out = [sentinel; 3];
    assert_eq!(entries(".", 0, &mut out), 2);
    assert_eq!(&out[0].name[..4], b"sub\0");
    assert_eq!(out[0].kind, 2);
    assert_eq!(out[0].size, 0);
    assert_eq!(&out[1].name[..5], b"file\0");
    assert_eq!(out[1].kind, 1);
    assert_eq!(out[1].size, 7);
    assert_eq!(out[2], sentinel);
    assert!(!out[..2].iter().any(|e| &e.name[..2] == b".."));
    let mut page = [sentinel; 1];
    assert_eq!(entries(".", 1, &mut page), 1);
    assert_eq!(page[0], out[1]);
    assert_eq!(entries(".", 2, &mut page), 0);
    assert_eq!(page[0], out[1]);
    let mut req = [b".".as_ptr() as u64, 1, 0, out.as_mut_ptr() as u64, 3, 0];
    let ptr = req.as_ptr() as usize;
    assert_eq!(syscall(1015, [ptr, 47, 1]), EINVAL);
    assert_eq!(syscall(1015, [ptr, 48, 2]), EINVAL);
    req[5] = 1;
    assert_eq!(syscall(1015, [ptr, 48, 1]), EINVAL);
    req[5] = 0;
    req[4] = 65;
    assert_eq!(syscall(1015, [ptr, 48, 1]), EINVAL);
    req[4] = 3;
    req[3] = usize::MAX as u64;
    assert_eq!(syscall(1015, [ptr, 48, 1]), EFAULT);
    req[3] = out.as_mut_ptr() as u64;
    req[0] = usize::MAX as u64;
    assert_eq!(syscall(1015, [ptr, 48, 1]), EFAULT);
    assert_eq!(out[2], sentinel);
    line(format_args!("USER directory enumeration names=sub,file kinds=2,1 sizes=0,7 internal=0 tail=unchanged page=1 end=0 malformed=-22 pointer=-14\n"));
}
fn paths() {
    assert_eq!(dm("da"), 0);
    assert_eq!(dm("da/sub"), 0);
    let id = identity("/da");
    assert_eq!(dc("//da///sub/"), 0);
    cwd("/da/sub");
    assert_eq!(current(), identity("/da/sub"));
    assert_eq!(dc(".."), 0);
    assert_eq!(current(), id);
    cwd("/da");
    assert_eq!(dc("."), 0);
    let f = create("file", b"content");
    assert_eq!(close(f), 0);
    content("/da/./file", b"content");
    for (p, error) in [
        ("missing/../file", -2),
        ("file/../file", -20),
        ("file/child", -20),
        ("file/", -20),
    ] {
        assert_eq!(open(p, 0), error);
        event(p, id, error);
    }
    let before = stats();
    for (p, error) in [
        ("", -22),
        ("bad@name", -22),
        ("abcdefghijklmnopqrstuvwxyz12", -36),
    ] {
        assert_eq!(dm(p), error);
        restored(before);
        assert_eq!(current(), id);
    }
    assert_eq!(syscall(1011, [usize::MAX, 4, 0]), EFAULT);
    assert_eq!(syscall(1011, [usize::MAX, 256, 0]), -36);
    restored(before);
    let mut small = [0xa5; 2];
    assert_eq!(syscall(1014, [small.as_mut_ptr() as usize, 2, 0]), -34);
    assert_eq!(small, [0xa5; 2]);
    assert_eq!(syscall(1014, [usize::MAX, 256, 0]), EFAULT);
    enumeration();
    let mut out = [Entry::empty(); 1];
    assert_eq!(entries(".", 0, &mut out), 1);
    assert_eq!(entries(".", 1, &mut out), 1);
    assert_eq!(entries(".", 2, &mut out), 0);
    assert_eq!(entries("file", 0, &mut out), -20);
    assert_eq!(dm("file"), -17);
    assert_eq!(dr("file"), -20);
    assert_eq!(unlink("sub"), -21);
    let before = stats();
    for path in ["/", "///", "/.", "/.."] {
        let result = unlink(path);
        let rmdir = dr("/");
        let after = stats();
        let now = current();
        let inode = identity(path);
        line(format_args!("USER directory root-unlink path={} result={} rmdir={} inode={} cwd_before={} cwd_after={} blocks_before={} blocks_after={} inodes_before={} inodes_after={} logical_before={} logical_after={}\n", path, result, rmdir, inode, id, now, before.free_data_blocks, after.free_data_blocks, before.free_inodes, after.free_inodes, before.logical_bytes, after.logical_bytes));
        assert_eq!(result, -21);
        assert_eq!(rmdir, -16);
        assert_eq!(inode, 0);
        assert_eq!(now, id);
        restored(before);
        cwd("/da");
        content("file", b"content");
    }
    assert_eq!(dr("."), -22);
    assert_eq!(dr(".."), -22);
    assert_eq!(dr("/"), -16);
    assert_eq!(dr("/da"), -39);
    assert_eq!(dm("empty"), 0);
    let empty = identity("empty");
    assert_eq!(dc("empty"), 0);
    assert_eq!(dr("/da/empty"), -16);
    event("busy-self", empty, -16);
    assert_eq!(dc(".."), 0);
    assert_eq!(dr("empty"), 0);
    event("released-self", empty, 0);
    assert_eq!(unlink("file"), 0);
    assert_eq!(dr("sub"), 0);
    assert_eq!(dc("/"), 0);
    assert_eq!(dr("da"), 0);
    assert_eq!(dc(".."), 0);
    cwd("/");
    event("paths-complete", 0, 0);
}
fn boundaries() {
    let name = "abcdefghijklmnopqrstuvwxyz1";
    let mut longest = [b'/'; 256];
    let mut len = 0;
    for depth in 1..=8 {
        assert_eq!(dm(name), 0);
        assert_eq!(dc(name), 0);
        longest[len] = b'/';
        len += 1;
        longest[len..len + name.len()].copy_from_slice(name.as_bytes());
        len += name.len();
        let expected = core::str::from_utf8(&longest[..len]).unwrap();
        cwd(expected);
        assert_eq!(current(), identity(expected));
        assert!(depth <= 8);
    }
    let before = stats();
    let id = current();
    assert_eq!(dm("ninth"), -36);
    assert_eq!(current(), id);
    restored(before);
    let p = core::str::from_utf8(&longest[..255]).unwrap();
    assert_eq!(dc(p), 0);
    cwd(core::str::from_utf8(&longest[..len]).unwrap());
    for _ in 0..8 {
        assert_eq!(dc(".."), 0);
        assert_eq!(dr(name), 0);
    }
    cwd("/");
    let original = brk(0);
    assert!(original > 0);
    let page = (original as usize + 4095) & !4095;
    assert_eq!(brk(page + 8192), (page + 8192) as isize);
    let addr = page + 4094;
    let bytes = b"cross-page";
    unsafe {
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), addr as *mut u8, bytes.len());
    }
    assert_eq!(syscall(1011, [addr, bytes.len(), 0]), 0);
    assert_eq!(dc("cross-page"), 0);
    cwd("/cross-page");
    assert_eq!(dc("/"), 0);
    assert_eq!(dr("cross-page"), 0);
    let tail = page + 8190;
    unsafe {
        (tail as *mut u8).write(b'x');
        ((tail + 1) as *mut u8).write(b'x');
    }
    assert_eq!(dm("enum"), 0);
    let f = create("enum/item", b"abc");
    assert_eq!(close(f), 0);
    let ep = b"enum";
    let mut req = [ep.as_ptr() as u64, 4, 0, (page + 4096 + 64) as u64, 1, 0];
    let rp = page + 4096 - 24;
    unsafe {
        core::ptr::copy_nonoverlapping(req.as_ptr() as *const u8, rp as *mut u8, 48);
    }
    assert_eq!(syscall(1015, [rp, 48, 1]), 1);
    let entry = unsafe { *((page + 4096 + 64) as *const Entry) };
    assert_eq!(&entry.name[..5], b"item\0");
    assert_eq!(entry.kind, 1);
    assert_eq!(entry.size, 3);
    req[3] = (page + 4096 - 24) as u64;
    assert_eq!(syscall(1015, [req.as_ptr() as usize, 48, 1]), 1);
    let crossed = unsafe { *((page + 4096 - 24) as *const Entry) };
    assert_eq!(crossed, entry);
    assert_eq!(dc("enum"), 0);
    unsafe {
        ((page + 4099) as *mut u8).write(0xa5);
    }
    assert_eq!(syscall(1014, [page + 4094, 64, 0]), 5);
    assert_eq!(
        unsafe { core::slice::from_raw_parts((page + 4094) as *const u8, 5) },
        b"/enum"
    );
    assert_eq!(unsafe { *((page + 4099) as *const u8) }, 0xa5);
    assert_eq!(dc("/"), 0);
    req[3] = tail as u64;
    unsafe {
        (tail as *mut u8).write(0xa5);
        ((tail + 1) as *mut u8).write(0xa5);
    }
    assert_eq!(syscall(1015, [req.as_ptr() as usize, 48, 1]), EFAULT);
    assert_eq!(
        unsafe { core::slice::from_raw_parts(tail as *const u8, 2) },
        &[0xa5, 0xa5]
    );
    assert_eq!(unlink("enum/item"), 0);
    assert_eq!(dr("enum"), 0);
    unsafe {
        (tail as *mut u8).write(b'x');
        ((tail + 1) as *mut u8).write(b'x');
    }
    let s = stats();
    assert_eq!(syscall(1011, [tail, 4, 0]), EFAULT);
    restored(s);
    assert_eq!(open("xx", 0), ENOENT);
    assert_eq!(brk(original as usize), original);
    line(format_args!("USER directory boundaries depth=8 ninth=-36 path=255 component=27 crosspage=0 truncated=-14 partial=-2 enumcross=1 enumfault=-14 enumtail=unchanged enumoutcross=1 cwdoutcross=1\n"));
}
fn process(kind: &str, status: i32) {
    assert_eq!(dm("dp"), 0);
    assert_eq!(dm("dp/sub"), 0);
    assert_eq!(dc("dp"), 0);
    let id = current();
    let parent = getpid() as usize;
    let child = fork();
    assert!(child > 0 || child == 0);
    if child == 0 {
        waiting(parent);
        assert_eq!(current(), id);
        cwd("/dp");
        event("inherited", id, 0);
        assert_eq!(dc("sub"), 0);
        let own = current();
        cwd("/dp/sub");
        event("child-chdir", own, 0);
        if kind == "exec" {
            let r = exec("directory_exec");
            panic!("exec {}", r);
        }
        if kind == "failed" {
            assert_eq!(dm("directory_exec"), 0);
            assert_eq!(exec("directory_exec"), -21);
            assert_eq!(dr("directory_exec"), 0);
            let f = create("directory_exec", b"invalid-ELF");
            assert_eq!(close(f), 0);
            let held = opened("directory_exec", 0);
            assert_eq!(exec("directory_exec"), EINVAL);
            byte(held, b'i');
            assert_eq!(close(held), 0);
            assert_eq!(unlink("directory_exec"), 0);
            assert_eq!(exec("./missing-program"), ENOENT);
            assert_eq!(exec("missing-program"), ENOENT);
            assert_eq!(current(), own);
            cwd("/dp/sub");
            event("exec-failed", own, -2);
        }
        if kind == "fault" {
            unsafe {
                core::arch::asm!("ld zero, 0(zero)");
            }
            panic!("fault returned");
        }
        exit(status);
    }
    line(format_args!(
        "USER directory process stage={} parent={} child={} inode={} status={}\n",
        kind, parent, child, id, status
    ));
    assert_eq!(users(id), 2);
    event("parent-before-wait", id, 0);
    reap(child, status);
    assert_eq!(current(), id);
    cwd("/dp");
    assert_eq!(users(id), 1);
    event("parent-after-wait", id, status as isize);
    assert_eq!(dr("sub"), 0);
    assert_eq!(dc("/"), 0);
    assert_eq!(dr("dp"), 0);
    event("process-released", id, 0);
}
fn objects() {
    let original = stats();
    assert_eq!(dm("oa"), 0);
    assert_eq!(dm("ob"), 0);
    let baseline = stats();
    let old = create("oa/same", b"old");
    let old_id = syscall(1102, [0, old, 0]);
    let other = create("ob/same", b"other");
    assert_eq!(close(other), 0);
    content("ob/same", b"other");
    assert_eq!(unlink("oa/same"), 0);
    let held = stats();
    assert_eq!(held.logical_bytes, baseline.logical_bytes + 8);
    assert_eq!(held.unlinked_files, 1);
    let new = create("oa/same", b"new");
    let new_id = syscall(1102, [0, new, 0]);
    assert!(old_id > 0 && new_id > 0 && old_id != new_id);
    assert_eq!(close(new), 0);
    content("oa/same", b"new");
    assert_eq!(syscall(READ, [old, usize::MAX, 1]), EFAULT);
    assert_eq!(unlink("oa/same"), 0);
    assert_eq!(dr("oa"), 0);
    let mut byte = [0];
    assert_eq!(read(old, &mut byte), 0);
    assert_eq!(write(old, b"!"), 1);
    assert_eq!(stats().logical_bytes, baseline.logical_bytes + 9);
    assert_eq!(close(old), 0);
    assert_eq!(unlink("ob/same"), 0);
    assert_eq!(dr("ob"), 0);
    restored(original);
    line(format_args!("USER directory objects old={} new={} held_logical={} baseline_logical={} held_unlinked=1 other=other replacement=new rmdir_held=0 lastclose=0\n",old_id,new_id,held.logical_bytes,baseline.logical_bytes));
}
fn cross_process() {
    let original = stats();
    assert_eq!(dm("ca"), 0);
    assert_eq!(dm("cb"), 0);
    let f = create("ca/file", b"abc");
    assert_eq!(close(f), 0);
    assert_eq!(dc("ca"), 0);
    let directory = current();
    let fd = opened("file", 0);
    let inode = syscall(1102, [0, fd, 0]);
    byte(fd, b'a');
    let parent = getpid() as usize;
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        waiting(parent);
        assert_eq!(dc("/cb"), 0);
        assert_eq!(syscall(1102, [0, fd, 0]), inode);
        assert_eq!(syscall(1102, [3, fd, 0]), 1);
        assert_eq!(stats().logical_bytes, original.logical_bytes + 3);
        byte(fd, b'b');
        assert_eq!(write(fd, b"x"), EBADF);
        assert_eq!(dr("/ca"), 0);
        let reclaimed = syscall(1102, [4, 0, 0]);
        assert_eq!(close(fd), 0);
        assert_eq!(syscall(1102, [4, 0, 0]), reclaimed + 1);
        assert_eq!(stats().logical_bytes, original.logical_bytes);
        line(format_args!("USER directory cross-child pid={} inode={} cwd={} removed_dir={} byte=98 write=-9 logical_before={} logical_after={} reclaimed_delta=1 status=76\n",getpid(),inode,current(),directory,original.logical_bytes+3,stats().logical_bytes));
        exit(76);
    }
    assert_eq!(dc("/cb"), 0);
    assert_eq!(unlink("/ca/file"), 0);
    assert_eq!(close(fd), 0);
    assert_eq!(dc("/"), 0);
    assert_eq!(dr("ca"), -16);
    line(format_args!(
        "USER directory cross-start parent={} child={} inode={} directory={} busy=-16 logical={}\n",
        parent,
        child,
        inode,
        directory,
        stats().logical_bytes
    ));
    reap(child, 76);
    assert_eq!(open("ca", 0), ENOENT);
    assert_eq!(dr("cb"), 0);
    restored(original);
    line(format_args!(
        "USER directory cross-done parent={} child={} inode={} directory={} status=76 restored=1\n",
        parent, child, inode, directory
    ));
}
fn orphan() {
    assert_eq!(dm("orphan-dir"), 0);
    assert_eq!(dc("orphan-dir"), 0);
    let id = current();
    let supervisor = getpid() as usize;
    let middle = fork();
    assert!(middle >= 0);
    if middle == 0 {
        waiting(supervisor);
        let child = fork();
        assert!(child >= 0);
        if child > 0 {
            line(format_args!(
                "USER directory orphan-middle pid={} child={} inode={}\n",
                getpid(),
                child,
                id
            ));
            exit(74);
        }
        let own = getpid() as usize;
        let mut detached = false;
        for _ in 0..256 {
            let (t, n) = tasks();
            if t[..n].iter().any(|x| x.pid == own && x.parent == 0) {
                detached = true;
                break;
            }
            yield_now();
        }
        assert!(detached);
        assert_eq!(current(), id);
        cwd("/orphan-dir");
        line(format_args!(
            "USER directory orphan-child pid={} parent=0 inode={} cwd={}\n",
            own,
            id,
            current()
        ));
        exit(75);
    }
    line(format_args!(
        "USER directory orphan-start supervisor={} middle={} inode={}\n",
        supervisor, middle, id
    ));
    assert_eq!(dc("/"), 0);
    assert_eq!(dr("orphan-dir"), -16);
    reap(middle, 74);
    let mut alone = false;
    for _ in 0..256 {
        if tasks().1 == 1 {
            alone = true;
            break;
        }
        yield_now();
    }
    assert!(alone);
    assert_eq!(users(id), 0);
    assert_eq!(dr("orphan-dir"), 0);
    line(format_args!(
        "USER directory orphan-done supervisor={} middle={} inode={} users=0 result=0\n",
        supervisor, middle, id
    ));
}
fn fork_failure() {
    assert_eq!(dm("fork-dir"), 0);
    assert_eq!(dc("fork-dir"), 0);
    let id = current();
    let m = memory();
    assert_eq!(syscall(1100, [10, 0, 0]), 0);
    assert_eq!(fork(), ENOMEM);
    assert_eq!(current(), id);
    assert_eq!(users(id), 1);
    let after = memory();
    assert_eq!(m.frames, after.frames);
    assert_eq!(m.used, after.used);
    line(format_args!("USER directory fork-failure pid={} inode={} cwd={} users=1 result=-12 frames_before={} frames_after={} heap_before={} heap_after={}\n",getpid(),id,current(),m.frames,after.frames,m.used,after.used));
    assert_eq!(dc("/"), 0);
    assert_eq!(dr("fork-dir"), 0);
}
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    paths();
    boundaries();
    process("normal", 71);
    process("failed", 72);
    process("exec", 73);
    process("fault", -11);
    objects();
    cross_process();
    orphan();
    fork_failure();
    line(format_args!("USER directory complete groups=ABC\n"));
    0
}
