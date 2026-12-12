#![no_std]
#![no_main]
use mini_user::*;

const PAGE: usize = 4096;
const RW: usize = PROT_READ | PROT_WRITE;
const PRIVATE: usize = MAP_PRIVATE | MAP_ANONYMOUS;

fn map(pages: usize, flags: usize) -> usize {
    let p = mmap(pages * PAGE, RW, flags, usize::MAX, 0);
    assert!(p > 0, "map flags={} error={}", flags, p);
    p as usize
}

fn store(address: usize, value: u8) {
    unsafe { (address as *mut u8).write_volatile(value) }
}

fn load(address: usize) -> u8 {
    unsafe { (address as *const u8).read_volatile() }
}

fn tasks() -> ([TaskInfo; 8], usize) {
    let mut info = [TaskInfo::default(); 8];
    let n = syscall(TASKINFO, [0, info.as_mut_ptr() as usize, info.len()]);
    assert!(n > 0 && n <= 8);
    (info, n as usize)
}

fn zombie(child: usize) -> usize {
    for _ in 0..4096 {
        let (all, n) = tasks();
        if all[..n]
            .iter()
            .any(|p| p.pid == child && p.state == TASK_ZOMBIE && p.parent == getpid() as usize)
        {
            return n;
        }
        yield_now();
    }
    panic!("child {} did not exit", child)
}

fn wait(child: usize, expected: i32) {
    let mut status = 101;
    assert_eq!(waitpid(child, &mut status), child as isize);
    assert_eq!(status, expected);
    assert_eq!(waitpid(child, &mut status), ECHILD);
}

fn retirement() {
    const PAGES: usize = 64;
    let base = map(1, PRIVATE);
    store(base, 11);
    assert_eq!(tasks().1, 1);
    let initial = vmstat();
    let mut pids = [0; 3];
    for (i, pid) in pids.iter_mut().enumerate() {
        let child = fork();
        if child == 0 {
            let region = map(PAGES, PRIVATE);
            for index in 0..PAGES {
                store(region + index * PAGE, (index + 1) as u8);
            }
            let live = vmstat();
            println!(
                "USER ipc touched pid={} pages={} data={} tables={}",
                getpid(),
                PAGES,
                live.global_data_frames,
                live.global_table_frames
            );
            if i == 1 {
                assert_eq!(unsafe { mprotect(region, PAGE, PROT_READ) }, 0);
                store(region, 92);
                panic!("write to read-only page returned")
            }
            exit(51 + i as i32);
        }
        assert!(child > 0);
        *pid = child as usize;
        let count = zombie(*pid);
        assert_eq!(count, i + 2);
        let retired = vmstat();
        println!(
            "USER ipc zombie pid={} tasks={} data={}/{} tables={}/{}",
            child,
            count,
            initial.global_data_frames,
            retired.global_data_frames,
            initial.global_table_frames,
            retired.global_table_frames
        );
        assert_eq!(retired.global_table_frames, initial.global_table_frames);
        assert_eq!(retired.global_data_frames, initial.global_data_frames);
    }
    let before = vmstat();
    store(base, 12);
    let after = vmstat();
    assert_eq!(load(base), 12);
    if after.fork_mode == 0 {
        assert_eq!(after.cow_reuses, before.cow_reuses + 1);
        assert_eq!(after.cow_copies, before.cow_copies);
    }
    assert_eq!(syscall(WAITPID_BLOCK, [pids[0], 0, 0]), EFAULT);
    assert_eq!(zombie(pids[0]), 4);
    wait(pids[2], 53);
    wait(pids[0], 51);
    wait(pids[1], -11);
    assert_eq!(tasks().1, 1);
    assert_eq!(unsafe { munmap(base, PAGE) }, 0);
    println!(
        "USER ipc retired count=3 bad-status=-14 tasks=1 copies={} reused={}",
        after.cow_copies - before.cow_copies,
        after.cow_reuses - before.cow_reuses
    );
}

const SHARED: usize = MAP_SHARED | MAP_ANONYMOUS;

fn channel() -> [usize; 2] {
    let mut fds = [0; 2];
    assert_eq!(pipe(&mut fds), 0);
    fds
}

fn receive(fd: usize, expected: u8) {
    let mut byte = [0];
    assert_eq!(read(fd, &mut byte), 1);
    assert_eq!(byte, [expected]);
}

fn release(start: usize, pages: usize) {
    assert_eq!(unsafe { munmap(start, pages * PAGE) }, 0);
}

fn residency<const N: usize>(start: usize, expected: [u8; N]) {
    let mut bits = [99; N];
    assert_eq!(mincore(start, PAGE * N, &mut bits), 0);
    assert_eq!(bits, expected);
}

fn child_exchange(base: usize, private: usize, input: usize, output: usize) -> ! {
    let across = base + 2 * PAGE - 3;
    residency(base, [1, 0, 0, 0, 0]);
    assert_eq!(load(base), b'P');
    assert_eq!(load(private), b'p');
    store(base, b'C');
    store(private, b'c');
    // Kernel copyout is the first access to two adjacent pages in either task.
    assert_eq!(syscall(READ, [input, across, 6]), 6);
    store(base + 3 * PAGE, b'D');
    assert_eq!(unsafe { madvise(base + PAGE, 2 * PAGE, MADV_DONTNEED) }, 0);
    residency(base, [1, 0, 0, 1, 0]);
    release(base + PAGE, 1);
    let replacement = map(1, SHARED);
    assert_eq!(replacement, base + PAGE);
    assert_eq!(load(replacement + PAGE - 3), 0);
    store(replacement + PAGE - 3, b'X');
    println!(
        "USER ipc sent pid={} hot=C private=c dropped=2 replacement=X",
        getpid()
    );
    assert_eq!(write(output, b"Y"), 1);
    receive(input, b'!');
    assert_eq!(load(base + 4 * PAGE), b'E');
    assert_eq!(load(across + 3), b'd');
    assert_eq!(load(across), b'X');
    store(base + 3 * PAGE, b'B');
    println!(
        "USER ipc reply pid={} cold=E refault=d private=c wrote=B",
        getpid()
    );
    exit(54)
}

fn exchange() {
    let initial = vmstat();
    let base = map(5, SHARED);
    let private = map(1, PRIVATE);
    assert_eq!(vmstat().global_data_frames, initial.global_data_frames);
    residency(base, [0; 5]);
    assert_eq!(msync(base, PAGE), EINVAL);
    assert_eq!(load(base), 0);
    store(base, b'P');
    store(private, b'p');
    let outgoing = channel();
    let incoming = channel();
    let child = fork();
    if child == 0 {
        assert_eq!(close(outgoing[1]), 0);
        assert_eq!(close(incoming[0]), 0);
        child_exchange(base, private, outgoing[0], incoming[1]);
    }
    assert!(child > 0);
    assert_eq!(close(outgoing[0]), 0);
    assert_eq!(close(incoming[1]), 0);
    assert_eq!(write(outgoing[1], b"abcdef"), 6);
    receive(incoming[0], b'Y');
    residency(base, [1, 0, 0, 0, 0]);
    assert_eq!(load(private), b'p');
    assert_eq!(load(base), b'C');
    let local = channel();
    let across = base + 2 * PAGE - 3;
    assert_eq!(syscall(WRITE, [local[1], across, 6]), 6);
    let mut content = [0; 6];
    assert_eq!(read(local[0], &mut content), 6);
    assert_eq!(&content, b"abcdef");
    let protected = base + 3 * PAGE;
    assert_eq!(unsafe { mprotect(protected, PAGE, PROT_READ) }, 0);
    assert_eq!(write(local[1], b"q"), 1);
    assert_eq!(syscall(READ, [local[0], protected, 1]), EFAULT);
    receive(local[0], b'q');
    assert_eq!(close(local[0]), 0);
    assert_eq!(close(local[1]), 0);
    assert_eq!(load(protected), b'D');
    store(base + 4 * PAGE, b'E');
    println!(
        "USER ipc received child={} hot=C private=p bytes=abcdef ro=-14 pending=q wrote=E",
        child
    );
    assert_eq!(write(outgoing[1], b"!"), 1);
    assert_eq!(close(outgoing[1]), 0);
    assert_eq!(close(incoming[0]), 0);
    wait(child as usize, 54);
    assert_eq!(load(protected), b'B');
    assert_eq!(unsafe { mprotect(protected, PAGE, RW) }, 0);
    assert_eq!(unsafe { madvise(base, 5 * PAGE, MADV_DONTNEED) }, 0);
    residency(base, [0; 5]);
    let pinned = vmstat();
    assert_eq!(pinned.global_data_frames, initial.global_data_frames + 6);
    assert_eq!(load(across), b'a');
    assert_eq!(load(protected), b'B');
    assert_eq!(vmstat().global_data_frames, pinned.global_data_frames);
    release(base + PAGE, 2);
    let partial = vmstat();
    assert_eq!(partial.global_data_frames + 2, pinned.global_data_frames);
    let hole = map(2, SHARED);
    assert_eq!(hole, base + PAGE);
    assert_eq!(load(across), 0);
    release(base, 5);
    release(private, 1);
    let end = vmstat();
    assert_eq!(end.heap_limit, initial.heap_limit);
    assert_eq!(end.global_data_frames, initial.global_data_frames);
    println!(
        "USER ipc released child={} peer=B data={}/{}/{}/{} reuse=0",
        child,
        initial.global_data_frames,
        pinned.global_data_frames,
        partial.global_data_frames,
        end.global_data_frames
    );
}

fn shared() {
    exchange();
    for (length, fd, offset, expected) in [
        (0, usize::MAX, 0, EINVAL),
        (usize::MAX, usize::MAX, 0, EINVAL),
        (PAGE, 3, 0, EINVAL),
        (PAGE, usize::MAX, PAGE, EINVAL),
        (vmstat().heap_limit, usize::MAX, 0, ENOMEM),
    ] {
        assert_eq!(mmap(length, RW, SHARED, fd, offset), expected);
    }
    println!("USER ipc invalid=4 no-space=-12");
}

fn replace() {
    let base = map(1, SHARED);
    let child = fork();
    if child == 0 {
        store(base, b'K');
        assert_eq!(exec("missing-ipc-program"), ENOENT);
        assert_eq!(load(base), b'K');
        println!("USER ipc exec pid={} rejected=-2 retained=K", getpid());
        exit(execv(&["io-init", "replaced"]) as i32);
    }
    assert!(child > 0);
    wait(child as usize, 56);
    residency(base, [0]);
    assert_eq!(load(base), b'K');
    release(base, 1);
    println!("USER ipc exec joined child={} observed=K", child);
}

// The leaf writes to a page that neither ancestor has faulted in. Its
// parent copies the wait status across that page and its read-only neighbor.
fn relay(round: u8) {
    let before = vmstat();
    let base = map(5, SHARED);
    let middle = base + 2 * PAGE;
    let code = 0x01020300 + round as i32;
    assert_eq!(unsafe { mprotect(middle, PAGE, PROT_READ) }, 0);
    let child = fork();
    if child == 0 {
        release(base, 1);
        release(base + 4 * PAGE, 1);
        let leaf = fork();
        if leaf == 0 {
            store(base + PAGE, 100 + round);
            exit(code);
        }
        assert!(leaf > 0);
        assert_eq!(zombie(leaf as usize), 3);
        let args = [leaf as usize, middle - 2, 0];
        assert_eq!(syscall(WAITPID_BLOCK, args), EFAULT);
        residency(base + PAGE, [0; 3]);
        assert_eq!(unsafe { mprotect(middle, PAGE, RW) }, 0);
        assert_eq!(syscall(WAITPID_BLOCK, args), leaf);
        residency(base + PAGE, [1, 1, 0]);
        assert_eq!(unsafe { madvise(base + PAGE, 2 * PAGE, MADV_DONTNEED) }, 0);
        residency(base + PAGE, [0; 3]);
        release(base + PAGE, 3);
        exit(55);
    }
    assert!(child > 0);
    wait(child as usize, 55);
    residency(base, [0; 5]);
    let cold = vmstat();
    assert_eq!(cold.global_data_frames, before.global_data_frames + 2);
    assert_eq!(cold.resident_pages, before.resident_pages);
    let byte = load(base + PAGE);
    assert_eq!(byte, 100 + round);
    let status = i32::from_le_bytes(core::array::from_fn(|i| load(middle - 2 + i)));
    assert_eq!(status, code);
    release(base, 5);
    assert_eq!(vmstat().global_data_frames, before.global_data_frames);
    println!(
        "USER ipc relay round={} child={} byte={} status={} cold=2 released=2",
        round, child, byte, status
    );
}

fn memory() -> (usize, usize, usize, usize) {
    let mut info = MemoryInfo::default();
    assert_eq!(syscall(MEMINFO, [&mut info as *mut _ as usize, 0, 0]), 0);
    let vm = vmstat();
    (
        info.frames,
        info.used,
        vm.global_data_frames,
        vm.global_table_frames,
    )
}

#[no_mangle]
pub extern "C" fn main(argc: usize, argv: usize) -> i32 {
    if argc == 2 {
        assert_eq!(unsafe { arg(1, argc, argv) }, Some("replaced"));
        let address = vmstat().heap_limit - PAGE;
        assert_eq!(syscall(WRITE, [1, address, 1]), EFAULT);
        let next = map(1, SHARED);
        assert_eq!(next, address);
        assert_eq!(load(next), 0);
        store(next, b'N');
        println!("USER ipc replaced pid={} old=-14 fresh=0 wrote=N", getpid());
        return 56;
    }
    retirement();
    shared();
    replace();
    relay(0);
    let base = memory();
    println!(
        "USER ipc baseline pages={} heap={} data={} tables={}",
        base.0, base.1, base.2, base.3
    );
    for round in 1..=8 {
        relay(round);
        assert_eq!(tasks().1, 1);
        let after = memory();
        println!(
            "USER ipc stable round={} pages={} heap={} data={} tables={}",
            round, after.0, after.1, after.2, after.3
        );
        assert_eq!(after, base);
    }
    0
}
