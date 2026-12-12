#![no_std]
#![no_main]

use mini_user::*;

const PAGE: usize = 4096;

fn opened(name: &str, mode: usize) -> usize {
    let fd = open(name, mode);
    assert!(fd >= 3, "open {} failed {}", name, fd);
    fd as usize
}

fn get(ptr: usize) -> u8 {
    unsafe { (ptr as *const u8).read_volatile() }
}

fn put(ptr: usize, value: u8) {
    unsafe { (ptr as *mut u8).write_volatile(value) }
}

fn channel() -> [usize; 2] {
    let mut ends = [0; 2];
    assert_eq!(pipe(&mut ends), 0);
    ends
}

fn receive(fd: usize, value: u8) {
    let mut buf = [0];
    assert_eq!(read(fd, &mut buf), 1);
    assert_eq!(buf, [value]);
}

fn child(data: [usize; 2], ack: [usize; 2]) -> ! {
    assert_eq!(close(data[0]), 0);
    assert_eq!(close(ack[1]), 0);
    let fd = opened("sample", OPEN_READ_WRITE);
    let address = mmap(3 * PAGE, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    assert!(address > 0);
    let file = address as usize;
    assert_eq!(close(fd), 0);
    let second = opened("foreign", OPEN_READ_WRITE);
    assert_eq!(second, fd);
    let unrelated = mmap(2 * PAGE, PROT_READ | PROT_WRITE, MAP_SHARED, second, 0);
    assert!(unrelated > 0);
    assert_eq!(close(second), 0);
    put(file + 2, b'S');
    put(file + PAGE, b'C');
    put(file + 2 * PAGE, b'T');
    assert!((unrelated as usize) < file);
    put(unrelated as usize, b'!');
    put(unrelated as usize + PAGE, b'F');
    println!(
        "USER sync child={} dirty=3 unrelated=2 fd-reused=1",
        getpid()
    );
    assert_eq!(write(data[1], b"1"), 1);
    receive(ack[0], b'?');
    // A partial flush cleaned page zero before page one failed.
    // A second store must dirty page zero again, even on an error return.
    assert_eq!(get(file + 2), b'S');
    put(file + 2, b'H');
    assert_eq!(write(data[1], b"2"), 1);
    receive(ack[0], b'!');
    put(file + 3, b'Z');
    put(file + PAGE + 1, b'Y');
    put(file + 2 * PAGE + 5, b'!');
    println!("USER sync child={} after-barrier=Z,Y,!", getpid());
    exit(45);
}

fn synchronize(read_fd: usize) {
    let data = channel();
    let ack = channel();
    assert_eq!(fsync(0), EBADF);
    assert_eq!(fsync(data[0]), EBADF);
    assert_eq!(fsync(usize::MAX), EBADF);
    let pid = fork();
    if pid == 0 {
        assert_eq!(close(read_fd), 0);
        child(data, ack);
    }
    assert!(pid > 0);
    assert_eq!(close(data[1]), 0);
    assert_eq!(close(ack[0]), 0);
    receive(data[0], b'1');
    // This process has no mapping. The child has already closed both fds.
    assert_eq!(fsync(read_fd), EIO);
    println!("USER sync partial child={} page=1 result=-5", pid);
    assert_eq!(write(ack[1], b"?"), 1);
    receive(data[0], b'2');
    let writer = opened("sample", OPEN_WRITE_ONLY);
    assert_eq!(fsync(writer), 0);
    assert_eq!(close(writer), 0);
    assert_eq!(fsync(writer), EBADF);
    // Neither exit nor final unmap has run. The host reads exact sectors
    // of the disposable image before acknowledging the checkpoint.
    println!("USER sync checkpoint child={} retry=0 probe=ready", pid);
    let mut next = [0];
    assert_eq!(read_wait(0, &mut next), 1);
    assert_eq!(next, [b'R']);
    assert_eq!(write(ack[1], b"!"), 1);
    assert_eq!(close(data[0]), 0);
    assert_eq!(close(ack[1]), 0);
    let mut status = 0;
    assert_eq!(waitpid(pid as usize, &mut status), pid);
    assert_eq!(status, 45);
    // A failed exit writeback has no return channel in the child. The
    // volume reports it once, and other dirty pages must not be forgotten.
    let anon = mmap(
        PAGE,
        PROT_READ | PROT_WRITE,
        MAP_SHARED | MAP_ANONYMOUS,
        usize::MAX,
        0,
    );
    assert!(anon > 0);
    let released = unsafe { munmap(anon as usize, PAGE) };
    let absent = mincore(anon as usize, PAGE, &mut [0]);
    let delayed = fsync(read_fd);
    let retry = fsync(read_fd);
    println!(
        "USER sync anon-unmap={} absent={} delayed={} retry={}",
        released, absent, delayed, retry
    );
    assert_eq!((released, absent, delayed, retry), (0, ENOMEM, EIO, 0));
    let probe = opened("sample", OPEN_READ_ONLY);
    let mut content = [0; 4];
    assert_eq!(read(probe, &mut content), 4);
    assert_eq!(close(probe), 0);
    println!("USER sync exit-error=-5 retry=0 observed={:?}", content);
    assert_eq!(&content, b"FDHZ");
    receive(read_fd, b'a');
    println!("USER sync joined child={} status=45 cursor=a", pid);
}

fn reboot(fd: usize) {
    let base = mmap(3 * PAGE, PROT_READ, MAP_PRIVATE, fd, 0);
    assert!(base > 0);
    let file = base as usize;
    for (offset, bytes) in [
        (0, &b"FDHZ"[..]),
        (PAGE, &b"CYld"[..]),
        (2 * PAGE, &b"Tndin!"[..]),
    ] {
        for (i, byte) in bytes.iter().enumerate() {
            assert_eq!(get(file + offset + i), *byte);
        }
    }
    assert_eq!(fstat(fd).unwrap().size_bytes, 8198);
    assert_eq!(unsafe { munmap(file, 3 * PAGE) }, 0);
    let unrelated = opened("foreign", OPEN_READ_ONLY);
    let mut bytes = [0; 4];
    assert_eq!(read(unrelated, &mut bytes), 4);
    assert_eq!(&bytes, b"!ELF");
    let last = mmap(PAGE, PROT_READ, MAP_PRIVATE, unrelated, PAGE);
    assert!(last > 0);
    for (index, byte) in b"Follow".iter().enumerate() {
        assert_eq!(get(last as usize + index), *byte);
    }
    assert_eq!(unsafe { munmap(last as usize, PAGE) }, 0);
    assert_eq!(close(unrelated), 0);
    println!("USER sync reboot sample=FDHZ,CYld,Tndin! foreign=!ELF,Follow size=8198");
}

#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let fd = opened("sample", OPEN_READ_WRITE);
    let other = opened("sample", OPEN_READ_ONLY);
    let mut first = [0; 4];
    assert_eq!(read(other, &mut first), 4);
    if first[0] == b'F' {
        assert_eq!(&first, b"FDHZ");
        reboot(fd);
        assert_eq!(close(other), 0);
        assert_eq!(close(fd), 0);
        return 0;
    }
    assert_eq!(&first, b"\x7fELF");
    let address = mmap(PAGE, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    assert!(address > 0);
    let addr = address as usize;
    assert_eq!(get(addr), 127);
    put(addr + 1, b'D');
    // The device rejects the first writeback after the cache accepted F.
    assert_eq!(write(fd, b"F"), EIO);
    assert_eq!(read(fd, &mut first), 4);
    println!(
        "USER sync failed-write errno=-5 mapped={} read={:?}",
        get(addr),
        first
    );
    assert_eq!(get(addr), b'F');
    assert_eq!(&first, b"FDLF");
    assert_eq!(fsync(fd), EIO);
    assert_eq!(fsync(other), 0);
    receive(fd, b'a');
    assert_eq!(unsafe { munmap(addr, PAGE) }, 0);
    assert_eq!(close(fd), 0);
    println!("USER sync barrier=-5 retry=0 cursor=a data=FDLF");
    synchronize(other);
    assert_eq!(close(other), 0);
    0
}
