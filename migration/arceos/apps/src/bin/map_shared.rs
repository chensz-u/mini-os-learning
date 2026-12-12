#![no_std]
#![no_main]
use mini_user::*;

const PAGE: usize = 4096;
const RW: usize = PROT_READ | PROT_WRITE;
const SIZE: usize = 2 * PAGE + 6;

fn opened(name: &str, mode: usize) -> usize {
    let fd = open(name, mode);
    assert!(fd >= 3, "open {} failed {}", name, fd);
    fd as usize
}
fn map(fd: usize, offset: usize, len: usize, prot: usize) -> usize {
    let result = mmap(len, prot, MAP_SHARED, fd, offset);
    assert!(result > 0, "MAP_SHARED returned {}", result);
    result as usize
}
fn get(va: usize) -> u8 {
    unsafe { (va as *const u8).read_volatile() }
}
fn put(va: usize, value: u8) {
    unsafe { (va as *mut u8).write_volatile(value) }
}
fn release(start: usize, len: usize) {
    assert_eq!(unsafe { munmap(start, len) }, 0);
}
fn wait(child: isize, status: i32) {
    assert!(child > 0);
    let mut result = 0;
    assert_eq!(waitpid(child as usize, &mut result), child);
    assert_eq!(result, status);
}
fn check_ro_and_cursor(ro: usize, fd: usize, a: usize, b: usize) {
    assert_eq!(mmap(PAGE, RW, MAP_SHARED, ro, 0), EACCES);
    assert_eq!(unsafe { mprotect(b, PAGE, RW) }, EACCES);
    let wo = opened("sample", OPEN_WRITE_ONLY);
    assert_eq!(mmap(PAGE, PROT_READ, MAP_SHARED, wo, 0), EBADF);
    assert_eq!(close(wo), 0);
    assert_eq!(open("sample", OPEN_WRITE_ONLY | OPEN_TRUNCATE), EBUSY);
    let flags = MAP_SHARED | MAP_ANONYMOUS;
    assert_eq!(mmap(PAGE, RW, flags, fd, 0), EINVAL);
    let anon = mmap(PAGE, RW, flags, usize::MAX, 0);
    assert!(anon > 0);
    let anon = anon as usize;
    assert_eq!(anon + PAGE, a);
    assert_eq!(get(anon), 0);
    assert_eq!(msync(anon, PAGE), EINVAL);
    assert_eq!(msync(anon, PAGE * 2), EINVAL);
    assert_eq!(wait_word(a, 0), EINVAL);
    assert_eq!(wake_word(a, 1), EINVAL);
    release(anon, PAGE);
    println!("USER shared anonymous zero=0 file-fd=-22 msync=-22 mixed=-22 file-word=-22");
    assert_eq!(msync(a + 1, PAGE), EINVAL);
    assert_eq!(msync(a, 0), EINVAL);
    assert_eq!(syscall(MSYNC, [a, PAGE, 0]), EINVAL);
    assert_eq!(msync(a - PAGE, PAGE * 2), ENOMEM);
    assert_eq!(get(a), 127);
    put(a, b'A');
    let data = vmstat().global_data_frames;
    assert_eq!(get(b), b'A');
    assert_eq!(vmstat().global_data_frames, data);
    let mut byte = [0];
    assert_eq!(read(ro, &mut byte), 1);
    assert_eq!(byte, [b'A']);
    let private = mmap(PAGE, RW, MAP_PRIVATE, fd, 0) as usize;
    assert_eq!(get(private), b'A');
    put(private, b'P');
    assert_eq!(msync(private, PAGE), EINVAL);
    assert_eq!(msync(private, 2 * PAGE), EINVAL);
    assert_eq!(get(a), b'A');
    release(private, PAGE);
    assert_eq!(msync(a + PAGE, PAGE), 0);
    println!("USER shared alias value=A private=P readonly=-13 truncate=-16 gap=-12");
    // First write to file page zero must occur here, not at the range checks above.
    assert_eq!(msync(b, PAGE), EIO);
    assert_eq!((get(a), get(b)), (b'A', b'A'));
    assert_eq!(msync(a, PAGE), 0);
    println!("USER shared sync failure=-5 retry=0 value=A");
    // fd was advanced by exactly the first byte read in main.
    assert_eq!(write(fd, b"Q"), 1);
    assert_eq!((get(a + 1), get(b + 1)), (b'Q', b'Q'));
    assert_eq!(read(ro, &mut byte), 1);
    assert_eq!(byte, [b'Q']);
    assert_eq!(fstat(ro).unwrap().size_bytes, SIZE as u64);
    println!("USER shared cursor=Q fd-to-map=Q size=8198");
}

fn exchange(a: usize, b: usize, fd: usize) {
    let middle = map(fd, PAGE, 2 * PAGE, RW);
    assert_eq!(get(a + PAGE), b'b');
    let mut forward = [0; 2];
    let mut ack = [0; 2];
    assert_eq!(pipe(&mut forward), 0);
    assert_eq!(pipe(&mut ack), 0);
    let child = fork();
    let mut byte = [0];
    if child == 0 {
        assert_eq!(close(forward[0]), 0);
        assert_eq!(close(ack[1]), 0);
        put(a + PAGE, b'C'); // Already resident before fork, including in eager mode.
        put(a + 2 * PAGE, b'X'); // First fault after fork.
        assert_eq!(get(middle), b'C');
        assert_eq!(write(forward[1], b"!"), 1);
        assert_eq!(read(ack[0], &mut byte), 1);
        assert_eq!(byte, [b'?']);
        assert_eq!(get(b), b'Z');
        // The parent synced while this alias was writable. A second store
        // must dirty it again and survive the automatic exit writeback.
        put(a + PAGE, b'Y');
        println!("USER shared child pid={} seen=Z wrote=Y", getpid());
        exit(43);
    }
    assert!(child > 0);
    assert_eq!(close(forward[1]), 0);
    assert_eq!(close(ack[0]), 0);
    assert_eq!(read(forward[0], &mut byte), 1);
    assert_eq!(byte, [b'!']);
    assert_eq!((get(a + PAGE), get(middle + PAGE)), (b'C', b'X'));
    put(a, b'Z');
    assert_eq!(msync(a, 2 * PAGE), 0);
    println!("USER shared parent child={} live=CX sync=ZC", child);
    assert_eq!(write(ack[1], b"?"), 1);
    assert_eq!(close(forward[0]), 0);
    assert_eq!(close(ack[1]), 0);
    wait(child, 43);
    assert_eq!(get(middle), b'Y');
    assert_eq!(unsafe { mprotect(middle, PAGE, PROT_READ) }, 0);
    assert_eq!(unsafe { mprotect(middle, PAGE, RW) }, 0);
    assert_eq!(get(middle + PAGE), b'X');
    release(middle, 2 * PAGE);
    println!("USER shared joined pid={} status=43 observed=Y", child);
}

fn resources() -> [usize; 6] {
    let mut m = MemoryInfo::default();
    let mut fs = FsInfo::default();
    assert_eq!(syscall(MEMINFO, [&mut m as *mut _ as usize, 0, 0]), 0);
    assert_eq!(statfs(&mut fs), 0);
    assert_eq!(fs.unlinked_files, 0);
    assert_eq!(fs.open_descriptions, 0);
    let vm = vmstat();
    [
        m.frames,
        m.used,
        vm.global_data_frames,
        vm.global_table_frames,
        fs.free_data_blocks as usize,
        fs.free_inodes as usize,
    ]
}

fn orphan() {
    let fd = opened("old", OPEN_CREATE | OPEN_READ_WRITE);
    assert_eq!(write(fd, b"old"), 3);
    let addr = map(fd, 0, PAGE, RW);
    assert_eq!(unlink("old"), 0);
    assert_eq!(close(fd), 0);
    let new = opened("old", OPEN_CREATE | OPEN_READ_WRITE);
    assert_eq!(write(new, b"new"), 3);
    assert_eq!(get(addr), b'o');
    put(addr, b'O');
    assert_eq!(msync(addr, 1), 0);
    assert_eq!(close(new), 0);
    release(addr, PAGE);
    let check = opened("old", OPEN_READ_ONLY);
    let mut bytes = [0; 3];
    assert_eq!(read(check, &mut bytes), 3);
    assert_eq!(&bytes, b"new");
    assert_eq!(close(check), 0);
    assert_eq!(unlink("old"), 0);
}

fn memory() -> [usize; 4] {
    let mut m = MemoryInfo::default();
    assert_eq!(syscall(MEMINFO, [&mut m as *mut _ as usize, 0, 0]), 0);
    let vm = vmstat();
    [
        m.frames,
        m.used,
        vm.global_data_frames,
        vm.global_table_frames,
    ]
}

// A failed two-page copy must release the first page and its cache entry
// while the mapping itself is still live. The same fd supplies the input.
fn copy_rollback() {
    let fd = opened("sample", OPEN_READ_WRITE);
    let addr = map(fd, 2 * PAGE, 2 * PAGE, RW);
    let mut residency = [1; 2];
    let before = memory();
    assert_eq!(syscall(READ, [fd, addr + PAGE - 3, 6]), EIO);
    assert_eq!(mincore(addr, 2 * PAGE, &mut residency), 0);
    assert_eq!(residency, [0, 0]);
    let after = memory();
    println!(
        "USER shared rollback eof=-5 resident=00 before={:?} after={:?}",
        before, after
    );
    assert_eq!(before, after);
    let mut cursor = [0; 4];
    assert_eq!(read(fd, &mut cursor), 4);
    assert_eq!(&cursor, b"ZQDE");
    assert_eq!(get(addr), b'X');
    release(addr, 2 * PAGE);
    assert_eq!(close(fd), 0);
}

fn exec_write() {
    let child = fork();
    if child == 0 {
        let fd = opened("sample", OPEN_READ_WRITE);
        let ptr = map(fd, 0, PAGE, RW);
        assert_eq!(close(fd), 0);
        put(ptr + 3, b'E');
        assert_eq!(exec("missing"), ENOENT);
        assert_eq!(get(ptr + 3), b'E');
        println!("USER shared exec pid={} retained=E rejected=-2", getpid());
        exit(execv(&["io-init", "again"]) as i32);
    }
    wait(child, 44);
    println!("USER shared exec-wait pid={} status=44", child);
}

#[no_mangle]
pub extern "C" fn main(argc: usize, argv: usize) -> i32 {
    if argc == 2 {
        assert_eq!(unsafe { arg(1, argc, argv) }, Some("again"));
        let fd = opened("sample", OPEN_READ_ONLY);
        let mut bytes = [0; 4];
        assert_eq!(read(fd, &mut bytes), 4);
        assert_eq!(&bytes, b"ZQDE");
        assert_eq!(close(fd), 0);
        println!("USER shared replaced pid={} bytes=ZQDE", getpid());
        return 44;
    }
    let fd = opened("sample", OPEN_READ_WRITE);
    assert_eq!(fstat(fd).unwrap().size_bytes, SIZE as u64);
    let mut first = [0u8; 1];
    assert_eq!(read(fd, &mut first), 1);
    if first[0] == b'Z' {
        let a = map(fd, 0, SIZE, PROT_READ);
        for (i, c) in b"ZQDEU".iter().enumerate() {
            assert_eq!(get(a + i), *c);
        }
        assert_eq!(
            (get(a + PAGE), get(a + 2 * PAGE), get(a + 2 * PAGE + 1)),
            (b'Y', b'X', b'K')
        );
        assert_eq!(get(a + SIZE), 0);
        release(a, SIZE);
        assert_eq!(close(fd), 0);
        println!("USER shared reboot first=ZQDEU middle=Y tail=XK size=8198 padding=0");
        return 0;
    }
    assert_eq!(first, [127]);
    let ro = opened("sample", OPEN_READ_ONLY);
    let b = map(ro, 0, SIZE, PROT_READ);
    let a = map(fd, 0, SIZE, RW);
    check_ro_and_cursor(ro, fd, a, b);
    exchange(a, b, fd);
    // Kernel copyout into a nonresident alias must update the same page.
    let mut fds = [0; 2];
    assert_eq!(pipe(&mut fds), 0);
    assert_eq!(write(fds[1], b"K"), 1);
    assert_eq!(syscall(READ, [fds[0], a + 2 * PAGE + 1, 1]), 1);
    assert_eq!(get(b + 2 * PAGE + 1), b'K');
    assert_eq!(close(fds[0]), 0);
    assert_eq!(close(fds[1]), 0);
    assert_eq!(close(fd), 0);
    assert_eq!(close(ro), 0);
    put(a + SIZE, 42);
    assert_eq!(msync(b + 2 * PAGE, 6), 0);
    release(b, SIZE);
    put(a + 2, b'D');
    assert_eq!(unsafe { madvise(a, PAGE, MADV_DONTNEED) }, 0);
    assert_eq!(get(a + 2), b'D');
    release(a + PAGE, PAGE);
    assert_eq!(msync(a, SIZE), ENOMEM);
    release(a, SIZE);
    println!("USER shared copyout=K closed=2 discard=D gap=-12");
    exec_write();
    copy_rollback();
    let fd = opened("sample", OPEN_READ_WRITE);
    let last = map(fd, 0, PAGE, RW);
    assert_eq!(close(fd), 0);
    put(last + 4, b'U');
    release(last, PAGE);
    orphan();
    let base = resources();
    println!("USER shared baseline values={:?}", base);
    for i in 1..=8 {
        orphan();
        let now = resources();
        assert_eq!(base, now);
        println!("USER shared restored round={} values={:?}", i, now);
    }
    println!("USER shared committed first=ZQDEU middle=Y tail=XK size=8198");
    0
}
