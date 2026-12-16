#![no_std]
#![no_main]
use mini_user::*;

const PAGE: usize = 4096;
const RW: usize = PROT_READ | PROT_WRITE;
const ANON: usize = MAP_PRIVATE | MAP_ANONYMOUS;

fn mapped(raw: isize) -> usize {
    assert!(raw > 0, "mmap returned {}", raw);
    assert_eq!(raw as usize % PAGE, 0);
    raw as usize
}

fn anonymous() {
    let before = vmstat();
    let start = mapped(mmap(PAGE * 3, RW, ANON, usize::MAX, 0));
    assert_eq!(vmstat().resident_pages, before.resident_pages);
    unsafe {
        assert_eq!((start as *const u8).read_volatile(), 0);
        ((start + PAGE) as *mut u8).write_volatile(73);
        assert_eq!(vmstat().resident_pages, before.resident_pages + 2);
        assert_eq!(munmap(start, PAGE * 3), 0);
    }
    assert_eq!(vmstat().resident_pages, before.resident_pages);
    println!("USER mmap anon reserved=3 touched=2 released=2");
}

fn load(address: usize) -> u8 {
    unsafe { (address as *const u8).read_volatile() }
}
fn store(address: usize, byte: u8) {
    unsafe { (address as *mut u8).write_volatile(byte) }
}
fn remove(address: usize, bytes: usize) {
    assert_eq!(unsafe { munmap(address, bytes) }, 0);
}
fn wait(child: isize, expected: i32) {
    assert!(child > 0);
    let mut status = 127;
    assert_eq!(waitpid(child as usize, &mut status), child);
    assert_eq!(status, expected);
}
fn stats() -> FsInfo {
    let mut info = FsInfo::default();
    assert_eq!(statfs(&mut info), 0);
    info
}
fn memory() -> MemoryInfo {
    let mut m = MemoryInfo::default();
    assert_eq!(syscall(MEMINFO, [&mut m as *mut _ as usize, 0, 0]), 0);
    m
}
fn create(name: &str) -> usize {
    let fd = open(name, OPEN_CREATE | OPEN_TRUNCATE | OPEN_READ_WRITE);
    assert!(fd >= 3);
    fd as usize
}
fn check_file(fd: usize, byte: u8) {
    let mut data = [0];
    assert_eq!(read(fd, &mut data), 1);
    assert_eq!(data[0], byte);
}

fn zero_aliases() {
    let before = vmstat();
    let span = 64 * PAGE;
    let base = mapped(mmap(span, RW, ANON, usize::MAX, 0));
    for i in 0..64 {
        assert_eq!(load(base + i * PAGE), 0);
    }
    let hot = vmstat();
    let touched = hot.resident_pages - before.resident_pages;
    let data = hot.global_data_frames - before.global_data_frames;
    println!("USER mmap zero leaves={} physical={}", touched, data);
    assert_eq!(touched, 64);
    assert_eq!(data, 1);
    assert_eq!(unsafe { mprotect(base, PAGE, PROT_READ) }, 0);
    assert_eq!(unsafe { mprotect(base, PAGE, RW) }, 0);
    store(base, 71);
    assert_eq!(load(base + PAGE), 0);
    assert_eq!(vmstat().global_data_frames, before.global_data_frames + 2);
    // Cross-page copyout must prepare both private copies before publishing.
    let mut ends = [0; 2];
    assert_eq!(pipe(&mut ends), 0);
    assert_eq!(write(ends[1], b"pq"), 2);
    assert_eq!(syscall(READ, [ends[0], base + PAGE * 2 - 1, 2]), 2);
    assert_eq!(close(ends[0]), 0);
    assert_eq!(close(ends[1]), 0);
    assert_eq!(
        (load(base + PAGE * 2 - 1), load(base + PAGE * 2)),
        (b'p', b'q')
    );
    assert_eq!(vmstat().global_data_frames, before.global_data_frames + 4);
    for i in 3..64 {
        assert_eq!(
            (load(base + i * PAGE), load(base + i * PAGE + PAGE - 1)),
            (0, 0)
        );
    }
    let last = base + 63 * PAGE;
    remove(base, 63 * PAGE);
    assert_eq!(vmstat().global_data_frames, before.global_data_frames + 1);
    assert_eq!(unsafe { mprotect(last, PAGE, RW) }, 0);
    store(last, 72);
    let next = mapped(mmap(2 * PAGE, RW, ANON, usize::MAX, 0));
    assert_eq!(next + 2 * PAGE, last);
    let mut ends = [0; 2];
    assert_eq!(pipe(&mut ends), 0);
    assert_eq!(syscall(WRITE, [ends[1], next + PAGE - 1, 2]), 2);
    let mut bytes = [1, 1];
    assert_eq!(read(ends[0], &mut bytes), 2);
    assert_eq!(bytes, [0, 0]);
    assert_eq!(close(ends[0]), 0);
    assert_eq!(close(ends[1]), 0);
    assert_eq!((load(last), load(next)), (72, 0));
    assert_eq!(vmstat().global_data_frames, before.global_data_frames + 2);
    remove(next, 3 * PAGE);
    assert_eq!(vmstat().global_data_frames, before.global_data_frames);
    assert_eq!(vmstat().resident_pages, before.resident_pages);
    println!("USER mmap zero store=71 copyout=pq physical=4 survivor=72 refault=0 released=64");
}

fn boundaries() {
    let old = vmstat();
    for (len, prot, flags, fd, offset, errno) in [
        (0, RW, ANON, usize::MAX, 0, EINVAL),
        (usize::MAX, RW, ANON, usize::MAX, 0, EINVAL),
        (PAGE, 2, ANON, usize::MAX, 0, EINVAL),
        (PAGE, 5, ANON, usize::MAX, 0, EINVAL),
        (PAGE, RW, MAP_SHARED | MAP_PRIVATE, 3, 0, EINVAL),
        (PAGE, RW, ANON, 3, 0, EINVAL),
        (PAGE, RW, ANON, usize::MAX, PAGE, EINVAL),
        (PAGE, RW, MAP_PRIVATE, 1, 0, EBADF),
        (PAGE, RW, MAP_PRIVATE, 16, 0, EBADF),
        (old.heap_limit, RW, ANON, usize::MAX, 0, ENOMEM),
    ] {
        assert_eq!(mmap(len, prot, flags, fd, offset), errno);
    }
    let addr = mapped(mmap(2 * PAGE + 1, RW, ANON, usize::MAX, 0));
    assert_eq!(addr + 3 * PAGE, old.heap_limit);
    assert_eq!(vmstat().heap_limit, addr);
    assert_eq!(brk(addr + 1), EINVAL);
    assert_eq!(brk(0), old.brk as isize);
    assert_eq!(brk(addr), addr as isize);
    assert_eq!(mmap(1, RW, ANON, usize::MAX, 0), ENOMEM);
    assert_eq!(brk(old.brk), old.brk as isize);
    store(addr, 10);
    store(addr + PAGE, 11);
    store(addr + 2 * PAGE, 12);
    for (start, len) in [
        (addr + 1, PAGE),
        (addr, 0),
        (addr, usize::MAX),
        (old.heap_limit, PAGE),
        (old.heap_base - PAGE, PAGE),
    ] {
        assert_eq!(unsafe { munmap(start, len) }, EINVAL);
    }
    assert_eq!(load(addr + PAGE), 11);
    remove(addr + PAGE, 1);
    assert_eq!(syscall(WRITE, [1, addr + PAGE, 1]), EFAULT);
    let reuse = mapped(mmap(PAGE, RW, ANON, usize::MAX, 0));
    assert_eq!(reuse, addr + PAGE);
    assert_eq!(
        (load(addr), load(reuse), load(addr + 2 * PAGE)),
        (10, 0, 12)
    );
    remove(addr, PAGE * 3);
    assert_eq!(vmstat().heap_limit, old.heap_limit);
    assert_eq!(vmstat().resident_pages, old.resident_pages);
    println!("USER mmap ranges invalid=15 collision=-22 split=10/0/12 reuse=1");
}

fn file_and_fork() {
    let fd = create("mapped");
    for b in [b'A', b'B'] {
        for _ in 0..8 {
            assert_eq!(write(fd, &[b; 512]), 512);
        }
    }
    assert_eq!(write(fd, b"tail"), 4);
    assert_eq!(close(fd), 0);
    let wo = open("mapped", OPEN_WRITE_ONLY) as usize;
    assert_eq!(mmap(PAGE, RW, MAP_PRIVATE, wo, 0), EBADF);
    assert_eq!(close(wo), 0);
    let fd = open("mapped", OPEN_READ_ONLY) as usize;
    let original = fstat(fd).unwrap();
    assert_eq!((original.links, original.size_bytes), (1, 8196));
    assert_eq!(fstat(1).unwrap_err(), EBADF);
    assert_eq!(syscall(FSTAT, [fd, 0, 32]), EFAULT);
    assert_eq!(syscall(FSTAT, [fd, 0, 0]), EINVAL);
    assert_eq!(mmap(PAGE, RW, MAP_PRIVATE, fd, 1), EINVAL);
    assert_eq!(mmap(PAGE, RW, MAP_PRIVATE, fd, usize::MAX - 4095), EINVAL);
    let pages = vmstat().resident_pages;
    let area = mapped(mmap(3 * PAGE, PROT_READ, MAP_PRIVATE, fd, 0));
    remove(area + PAGE, PAGE);
    assert_eq!(load(area + 2 * PAGE), b't');
    assert_eq!(load(area + 2 * PAGE + 4), 0);
    assert_eq!(load(area), b'A');
    assert_eq!(syscall(READ, [fd, area, 1]), EFAULT);
    remove(area, 3 * PAGE);

    let private = mapped(mmap(PAGE + 4, RW, MAP_PRIVATE, fd, PAGE));
    assert_eq!(vmstat().resident_pages, pages);
    assert_eq!(load(private), b'B');
    check_file(fd, b'A');
    store(private, b'P');
    let disk = mapped(mmap(PAGE, PROT_READ, MAP_PRIVATE, fd, PAGE));
    assert_eq!(load(disk), b'B');
    remove(disk, PAGE);
    assert_eq!(close(fd), 0);
    assert_eq!(unlink("mapped"), 0);
    assert_eq!(fstat(fd).unwrap_err(), EBADF);
    let other = create("mapped");
    assert_ne!(fstat(other).unwrap().inode, original.inode);
    assert_eq!(write(other, b"new"), 3);
    assert_eq!(close(other), 0);
    let pinned = stats();
    assert_eq!(pinned.unlinked_files, 1);
    assert_eq!(pinned.open_descriptions, 0);
    assert_eq!(pinned.open_file_fds, 0);
    println!("USER mmap file offset=4096 cursor=A private=P disk=B tail=t/0 pins=1 fds=0");
    let child = fork();
    if child == 0 {
        assert_eq!(load(private), b'P');
        store(private, b'C');
        assert_eq!(load(private), b'C');
        assert_eq!(load(private + PAGE + 3), b'l');
        assert_eq!(load(private + PAGE + 4095), 0);
        if vmstat().fork_mode == 0 {
            assert!(vmstat().process_cow_copies > 0);
        }
        println!("USER mmap child pid={} private=C lazy=l/0", getpid());
        exit(41);
    }
    wait(child, 41);
    assert_eq!(load(private), b'P');
    assert_eq!(vmstat().resident_pages, pages + 1);
    assert_eq!(load(private + PAGE), b't');
    remove(private, PAGE + 4);
    assert_eq!(stats().unlinked_files, 0);
    let fd = open("mapped", 0) as usize;
    check_file(fd, b'n');
    assert_eq!(close(fd), 0);
    assert_eq!(unlink("mapped"), 0);
    assert_eq!(vmstat().resident_pages, pages);
    println!(
        "USER mmap parent child={} private=P lazy=t new=n reaped=41 pins=0",
        child
    );
}

// A mapped page may be the first source or destination of a syscall.
// The last heap bytes are implicit zeroes, even next to a cold file page.
fn mixed_source(source: usize) {
    assert_eq!(unsafe { madvise(source, PAGE, MADV_DONTNEED) }, 0);
    let mut ends = [0; 2];
    assert_eq!(pipe(&mut ends), 0);
    let before = vmstat();
    assert_eq!(brk(source - 1), (source - 1) as isize);
    assert_eq!(syscall(WRITE, [ends[1], source - 3, 6]), EFAULT);
    assert_eq!(brk(source), source as isize);
    assert_eq!(syscall(WRITE, [ends[1], source - 3, 6]), 6);
    let mut bytes = [1; 6];
    assert_eq!(read(ends[0], &mut bytes), 6);
    assert_eq!(&bytes, b"\0\0\0abc");
    let after = vmstat();
    let heap = after.heap_resident_pages - before.heap_resident_pages;
    let lazy = after.process_lazy - before.process_lazy;
    println!(
        "USER mmap mixed zero=3 file=abc heap={} lazy={}",
        heap, lazy
    );
    assert_eq!((heap, lazy), (0, 1));
    assert_eq!(brk(before.brk), before.brk as isize);
    assert_eq!(close(ends[0]), 0);
    assert_eq!(close(ends[1]), 0);
}

fn copy_paths() {
    let fd = create("copy");
    assert_eq!(write(fd, b"abcdef"), 6);
    assert_eq!(close(fd), 0);
    let fd = open("copy", 0) as usize;
    let before = vmstat();
    let area = mapped(mmap(2 * PAGE, RW, MAP_PRIVATE, fd, 0));
    // Reject the second page beyond EOF after preparing the first. No partial
    // copyout, page publication, or cursor consumption, even on the same fd.
    assert_eq!(syscall(READ, [fd, area + PAGE - 3, 6]), EIO);
    assert_eq!(vmstat().resident_pages, before.resident_pages);
    assert_eq!(vmstat().process_lazy, before.process_lazy);
    assert_eq!(syscall(READ, [fd, area + 3, 3]), 3);
    check_file(fd, b'd');
    assert_eq!(
        (load(area), load(area + 3), load(area + 5)),
        (b'a', b'a', b'c')
    );
    // Wrap abc|def at the ring end. The destination crosses EOF at the same split.
    let source = mapped(mmap(PAGE, PROT_READ, MAP_PRIVATE, fd, 0));
    let mut ends = [0; 2];
    assert_eq!(pipe(&mut ends), 0);
    let mut pad = [0; 1024 - 3];
    assert_eq!(write(ends[1], &pad), pad.len() as isize);
    let drain = pad.len() - 1;
    assert_eq!(read(ends[0], &mut pad[..drain]), drain as isize);
    assert_eq!(syscall(WRITE, [ends[1], source, 6]), 6);
    assert_eq!(read(ends[0], &mut pad[..1]), 1);
    assert_eq!(close(ends[1]), 0);
    let dest = area + PAGE - 3;
    let error = syscall(READ, [ends[0], dest, 6]);
    assert_eq!(error, EIO);
    assert_eq!([load(dest), load(dest + 1), load(dest + 2)], [0; 3]);
    let mut out = [0; 6];
    assert_eq!(read(ends[0], &mut out), 6);
    assert_eq!(&out, b"abcdef");
    assert_eq!(read(ends[0], &mut out), 0);
    assert_eq!(close(ends[0]), 0);
    assert_eq!(close(fd), 0);
    mixed_source(source);
    assert_eq!(unlink("copy"), 0);
    remove(source, PAGE);
    remove(area, 2 * PAGE);
    println!(
        "USER mmap copy eof=-5 published=0 same-fd=abc cursor=d wrapped={} kept=0 pipe=abcdef",
        error
    );
}

fn fault_case(kind: &str, address: usize, write: bool, status: i32) {
    println!("USER mmap fault case={} address={:#x}", kind, address);
    let child = fork();
    if child == 0 {
        if write {
            store(address, 99);
        } else {
            let _ = load(address);
        }
        exit(80);
    }
    wait(child, status);
    println!(
        "USER mmap resumed case={} pid={} status={}",
        kind, child, status
    );
}

fn protection() {
    let file = create("protect");
    for byte in [b'a', b'b', b'c'] {
        for _ in 0..8 {
            assert_eq!(write(file, &[byte; 512]), 512);
        }
    }
    assert_eq!(close(file), 0);
    let fd = open("protect", 0) as usize;
    let ptr = mapped(mmap(3 * PAGE, RW, MAP_PRIVATE, fd, 0));
    let mid = ptr + PAGE;
    let last = mid + PAGE;
    let baseline = vmstat().resident_pages;
    // A lazy split must keep the original second and third file offsets.
    assert_eq!(unsafe { mprotect(mid, 1, PROT_READ) }, 0);
    assert_eq!(vmstat().resident_pages, baseline);
    assert_eq!(syscall(READ, [fd, mid, 1]), EFAULT);
    assert_eq!((load(ptr), load(mid), load(last)), (b'a', b'b', b'c'));
    store(ptr, 11);
    store(last, 33);
    let child = fork();
    if child == 0 {
        // Restoring write must keep the shared physical leaf COW-protected.
        assert_eq!(unsafe { mprotect(mid, PAGE, RW) }, 0);
        store(mid, 22);
        assert_eq!(load(mid), 22);
        println!("USER mmap protect child={} middle=22", getpid());
        exit(43);
    }
    wait(child, 43);
    assert_eq!(load(mid), b'b');
    assert_eq!(syscall(READ, [fd, mid, 1]), EFAULT);
    assert_eq!(unsafe { mprotect(ptr, PAGE * 3, RW) }, 0);
    assert_eq!(syscall(READ, [fd, mid, 1]), 1);
    assert_eq!(load(mid), b'a');
    assert_eq!(unsafe { mprotect(mid, PAGE, PROT_READ) }, 0);
    fault_case("protect", mid, true, -11);
    assert_eq!(unsafe { mprotect(mid + 1, 1, RW) }, EINVAL);
    assert_eq!(unsafe { mprotect(mid, PAGE, 5) }, EINVAL);
    assert_eq!(
        unsafe { mprotect(vmstat().heap_base - PAGE, PAGE, RW) },
        EINVAL
    );
    remove(mid, PAGE);
    assert_eq!(unsafe { mprotect(ptr, 3 * PAGE, PROT_READ) }, ENOMEM);
    // The failed range operation must not change either neighbor.
    store(ptr, 12);
    store(last, 34);
    assert_eq!((load(ptr), load(last)), (12, 34));
    remove(ptr, 3 * PAGE);
    assert_eq!(close(fd), 0);
    assert_eq!(unlink("protect"), 0);
    assert_eq!(vmstat().resident_pages, baseline);
    println!(
        "USER mmap protect parent={} middle=b restored=a gap=-12 neighbors=12/34",
        getpid()
    );
}

fn fault_isolation() {
    let fd = create("fault-data");
    assert_eq!(write(fd, b"safe"), 4);
    let ptr = mapped(mmap(2 * PAGE, PROT_READ, MAP_PRIVATE, fd, 0));
    assert_eq!(close(fd), 0);
    assert_eq!(unlink("fault-data"), 0);
    fault_case("cold-ro", ptr, true, -11);
    assert_eq!(load(ptr), b's');
    fault_case("hot-ro", ptr, true, -11);
    fault_case("eof", ptr + PAGE, false, -7);
    assert_eq!(load(ptr), b's');
    remove(ptr, 2 * PAGE);
    fault_case("removed", ptr, false, -11);
    assert_eq!(stats().unlinked_files, 0);
}

fn discard() {
    let fd = create("reload");
    assert_eq!(write(fd, b"original"), 8);
    let ptr = mapped(mmap(PAGE, RW, MAP_PRIVATE, fd, 0));
    assert_eq!(close(fd), 0);
    let anon = mapped(mmap(2 * PAGE, RW, ANON, usize::MAX, 0));
    assert_eq!(anon + 2 * PAGE, ptr);
    let size = PAGE * 3 - 1;
    let mut presence = [99; 3];
    let pages = vmstat().resident_pages;
    assert_eq!(mincore(anon, size, &mut presence), 0);
    assert_eq!(presence, [0, 0, 0]);
    assert_eq!(mincore(anon, size, &mut presence[..2]), EINVAL);
    assert_eq!(syscall(MINCORE, [anon, size, 0]), EFAULT);
    assert_eq!(vmstat().resident_pages, pages);
    // The result straddles two cold pages in the queried range.
    store(ptr, b'P');
    let out = anon + PAGE - 1;
    assert_eq!(syscall(MINCORE, [anon, size, out]), 0);
    assert_eq!(mincore(anon, size, &mut presence), 0);
    assert_eq!(presence, [1, 1, 1]);
    assert_eq!([load(out), load(out + 1), load(out + 2)], [0, 0, 1]);
    assert_eq!(unsafe { madvise(anon + PAGE, PAGE, MADV_DONTNEED) }, 0);
    store(anon, 73);
    assert_eq!(mincore(anon, size, &mut presence), 0);
    assert_eq!(presence, [1, 0, 1]);
    let fd = open("reload", OPEN_WRITE_ONLY) as usize;
    assert_eq!(write(fd, b"file"), 4);
    assert_eq!(close(fd), 0);
    assert_eq!(unlink("reload"), 0);
    assert_eq!(load(ptr), b'P');
    let child = fork();
    if child == 0 {
        assert_eq!(unsafe { madvise(anon, size, MADV_DONTNEED) }, 0);
        assert_eq!(mincore(anon, size, &mut presence), 0);
        assert_eq!(presence, [0, 0, 0]);
        assert_eq!(load(anon), 0);
        assert_eq!(load(ptr), b'f');
        println!("USER mmap discard child={} reloaded=0/f", getpid());
        exit(44);
    }
    wait(child, 44);
    assert_eq!((load(anon), load(ptr)), (73, b'P'));
    assert_eq!(unsafe { madvise(ptr, 1, 0) }, EINVAL);
    remove(anon + PAGE, 1);
    assert_eq!(unsafe { madvise(anon, size, MADV_DONTNEED) }, ENOMEM);
    assert_eq!(mincore(anon, size, &mut presence), ENOMEM);
    assert_eq!((load(anon), load(ptr)), (73, b'P'));
    assert_eq!(unsafe { madvise(anon, 1, MADV_DONTNEED) }, 0);
    assert_eq!(unsafe { madvise(ptr, 1, MADV_DONTNEED) }, 0);
    assert_eq!(vmstat().resident_pages, pages);
    // Output aliases the sampled page. Its occupancy is sampled first.
    assert_eq!(syscall(MINCORE, [anon, PAGE, anon]), 0);
    assert_eq!(load(anon), 0);
    assert_eq!(mincore(anon, PAGE, &mut presence), 0);
    assert_eq!(presence[0], 1);
    assert_eq!(load(ptr), b'f');
    remove(anon, size);
    assert_eq!(stats().unlinked_files, 0);
    assert_eq!(vmstat().resident_pages, pages);
    println!(
        "USER mmap discard parent={} residency=000/101/000 private=73/P alias=0/1 cross=001/111 gap=-12",
        getpid()
    );
}

fn disk_fault() {
    // The harness injects one real sector error in this ELF's first page.
    let fd = open("exec_child", 0) as usize;
    let ptr = mapped(mmap(PAGE, PROT_READ, MAP_PRIVATE, fd, 0));
    assert_eq!(close(fd), 0);
    let pages = vmstat().resident_pages;
    fault_case("io", ptr, false, -7);
    assert_eq!(vmstat().resident_pages, pages);
    assert_eq!(
        (load(ptr), load(ptr + 1), load(ptr + 2), load(ptr + 3)),
        (0x7f, b'E', b'L', b'F')
    );
    assert_eq!(vmstat().resident_pages, pages + 1);
    remove(ptr, PAGE);
    assert_eq!(vmstat().resident_pages, pages);
    println!("USER mmap io retry=7f454c46 released=1");
}

fn console_atomicity() {
    let fd = create("stream");
    for _ in 0..8 {
        assert_eq!(write(fd, &[b'#'; 512]), 512);
    }
    let ptr = mapped(mmap(PAGE * 2, PROT_READ, MAP_PRIVATE, fd, 0));
    let count = vmstat().resident_pages;
    assert_eq!(syscall(WRITE, [1, ptr + PAGE - 256, 257]), EIO);
    assert_eq!(vmstat().resident_pages, count);
    assert_eq!(close(fd), 0);
    remove(ptr, 2 * PAGE);
    assert_eq!(unlink("stream"), 0);
    println!("USER mmap console eof=-5 emitted=0 published=0");
}

fn exec_and_exit() {
    let child = fork();
    if child == 0 {
        let fd = create("exec-map");
        assert_eq!(write(fd, b"exec"), 4);
        let ptr = mapped(mmap(PAGE, RW, MAP_PRIVATE, fd, 0));
        assert_eq!(close(fd), 0);
        assert_eq!(unlink("exec-map"), 0);
        assert_eq!(exec("no-such-program"), ENOENT);
        assert_eq!(load(ptr), b'e');
        println!("USER mmap exec pid={} rejected=-2 byte=e", getpid());
        exit(execv(&["io-init", "replaced"]) as i32);
    }
    wait(child, 42);
    assert_eq!(stats().unlinked_files, 0);
}

fn repeat() {
    let base = memory();
    let frames = vmstat();
    let fs = stats();
    println!(
        "USER mmap baseline pages={} heap={} data={} tables={} blocks={} inodes={}",
        base.frames,
        base.used,
        frames.global_data_frames,
        frames.global_table_frames,
        fs.free_data_blocks,
        fs.free_inodes
    );
    for round in 1..=8 {
        let fd = create("cycle");
        assert_eq!(write(fd, b"round"), 5);
        let ptr = mapped(mmap(PAGE, RW, MAP_PRIVATE, fd, 0));
        assert_eq!(unlink("cycle"), 0);
        assert_eq!(fstat(fd).unwrap().links, 0);
        assert_eq!(close(fd), 0);
        assert_eq!(load(ptr), b'r');
        store(ptr, round);
        remove(ptr, 1);
        let after = stats();
        let m = memory();
        let vm = vmstat();
        assert_eq!(after.unlinked_files, 0);
        assert_eq!(after.free_data_blocks, fs.free_data_blocks);
        assert_eq!(after.free_inodes, fs.free_inodes);
        assert_eq!(m.frames, base.frames);
        assert_eq!(m.used, base.used);
        assert_eq!(vm.global_data_frames, frames.global_data_frames);
        assert_eq!(vm.global_table_frames, frames.global_table_frames);
        println!(
            "USER mmap restored round={} pages={} heap={} data={} tables={} blocks={} inodes={}",
            round,
            m.frames,
            m.used,
            vm.global_data_frames,
            vm.global_table_frames,
            after.free_data_blocks,
            after.free_inodes
        );
    }
}

#[no_mangle]
pub extern "C" fn main(argc: usize, argv: usize) -> i32 {
    if argc == 2 {
        assert_eq!(unsafe { arg(1, argc, argv) }, Some("replaced"));
        assert_eq!(stats().unlinked_files, 0);
        let old = vmstat().heap_limit - PAGE;
        assert_eq!(syscall(WRITE, [1, old, 1]), EFAULT);
        println!("USER mmap replaced pid={} old=-14 pins=0", getpid());
        return 42;
    }
    anonymous();
    zero_aliases();
    boundaries();
    file_and_fork();
    copy_paths();
    fault_isolation();
    protection();
    exec_and_exit();
    console_atomicity();
    discard();
    disk_fault();
    repeat();
    0
}
