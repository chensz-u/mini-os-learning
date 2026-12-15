#![no_std]
#![no_main]
use mini_user::*;

#[path = "map_ipc/deadline.rs"]
mod deadline;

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
    let ack = channel();
    let parent = getpid() as usize;
    let child = fork();
    if child == 0 {
        assert_eq!(close(ack[1]), 0);
        assert_eq!(dup2(ack[0], 0), 0);
        assert_eq!(close(ack[0]), 0);
        store(base, b'K');
        blocked(parent);
        assert_eq!(exec("missing-ipc-program"), ENOENT);
        blocked(parent);
        assert_eq!(load(base), b'K');
        println!("USER ipc exec pid={} rejected=-2 retained=K", getpid());
        exit(execv(&["io-init", "replaced"]) as i32);
    }
    assert!(child > 0);
    assert_eq!(close(ack[0]), 0);
    // The new image cannot exit until it reads this acknowledgement.
    // Returning here proves exec itself retired the last peer mapping.
    assert_eq!(wait_word(base + 4, 0), EPIPE);
    assert_eq!(write(ack[1], b"R"), 1);
    assert_eq!(close(ack[1]), 0);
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
    let root = getpid() as usize;
    let signal = base + 3 * PAGE;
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
        // Explicit notification wins even when immediately followed by
        // detaching the remaining mappings. The signal page stays cold.
        blocked(root);
        assert_eq!(wake_word(signal, 1), 1);
        release(base + PAGE, 3);
        exit(55);
    }
    assert!(child > 0);
    let resumed = wait_word(signal, 0);
    assert_eq!(resumed, 0);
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
        "USER ipc relay round={} child={} byte={} status={} signaled=1 cold=2 released=2",
        round, child, byte, status
    );
}

fn blocked(pid: usize) {
    for _ in 0..4096 {
        let (tasks, n) = tasks();
        if tasks[..n]
            .iter()
            .any(|p| p.pid == pid && p.state == TASK_WAITING)
        {
            return;
        }
        yield_now();
    }
    panic!("word waiter {} did not block", pid)
}

unsafe fn word<'a>(base: usize) -> &'a core::sync::atomic::AtomicU32 {
    // Only used for individual atomic accesses to aligned mapped words.
    unsafe { core::sync::atomic::AtomicU32::from_ptr(base as *mut u32) }
}

fn word_contract() {
    let start = map(3, SHARED);
    let key = start + PAGE + 8;
    let private = map(1, PRIVATE);
    let mismatch = wait_word(key, 1);
    println!("USER ipc compare mismatch={}", mismatch);
    assert_eq!(mismatch, EAGAIN);
    assert_eq!(wait_word(key, 0), EPIPE);
    assert_eq!(wait_word(key + 2, 0), EINVAL);
    assert_eq!(wait_word(private, 0), EINVAL);
    assert_eq!(wake_word(private, 1), EINVAL);
    assert_eq!(wake_word(key, 0), EINVAL);
    assert_eq!(wake_word(key, 1), 0);
    assert_eq!(syscall(WAIT_WORD, [key, 1usize << 32, 0]), EINVAL);
    assert_eq!(syscall(WAKE_WORD, [key, 1, 1]), EINVAL);
    residency(start, [0; 3]);
    release(private, 1);
    assert_eq!(wait_word(private, 0), EFAULT);
    assert_eq!(wake_word(private, 1), EFAULT);
    println!("USER ipc word invalid=6 missing=-14 alone=-32 early=0 cold=3");

    let mut readers = [0; 2];
    for pid in &mut readers {
        let child = fork();
        if child == 0 {
            assert_eq!(unsafe { mprotect(start + PAGE, PAGE, PROT_READ) }, 0);
            assert_eq!(wait_word(key - PAGE, 0), 0);
            assert_eq!(wait_word(key, 0), 0);
            residency(start, [0; 3]);
            assert_eq!(
                unsafe { word(key) }.load(core::sync::atomic::Ordering::Acquire),
                0x80000007
            );
            assert_eq!(wait_word(key, 0), EAGAIN);
            exit(61);
        }
        assert!(child > 0);
        *pid = child as usize;
        blocked(*pid);
    }
    // Both slots re-register on a different page in the same object.
    assert_eq!(wake_word(key, 2), 0);
    let batch = wake_word(key - PAGE, 2);
    assert_eq!(batch, 2);
    for pid in readers {
        blocked(pid);
    }
    assert_eq!(wake_word(key + 4, 2), 0);
    assert_eq!(wake_word(key - PAGE, 2), 0);
    unsafe { word(key) }.store(0x80000007, core::sync::atomic::Ordering::Release);
    println!(
        "USER ipc word blocked={},{} batch={} neighbors=0 value=2147483655",
        readers[0], readers[1], batch
    );
    assert_eq!(wake_word(key, 1), 1);
    // Observe the actual scheduler state before waitpid can yield. A broadcast
    // followed by a predicate retry temporarily makes both children runnable.
    let (snapshot, n) = tasks();
    let asleep = snapshot[..n]
        .iter()
        .filter(|p| readers.contains(&p.pid) && p.state == TASK_WAITING)
        .count();
    assert_eq!(asleep, 1);
    let mut status = 0;
    let first = waitpid(usize::MAX, &mut status) as usize;
    assert!(readers.contains(&first));
    assert_eq!(status, 61);
    let last = readers[usize::from(first == readers[0])];
    blocked(last);
    println!(
        "USER ipc word first={} pending={} count=1 still-blocked={}",
        first, last, asleep
    );
    assert_eq!(wake_word(key, usize::MAX), 1);
    assert_eq!(wake_word(key, 1), 0);
    wait(last, 61);
    assert_eq!(wait_word(key, 0x80000007), EPIPE);
    release(start, 3);
    println!("USER ipc word last={} count=1 duplicate=0", last);
}

// The lower slot parks on a separate gate first. Only after the higher
// slot is asleep on key do we let the lower slot join it.
fn registration_order() {
    let key = map(1, SHARED);
    let mut readers = [0; 2];
    for (i, pid) in readers.iter_mut().enumerate() {
        let child = fork();
        if child == 0 {
            if i == 0 {
                assert_eq!(wait_word(key + 4, 0), 0);
            }
            assert_eq!(wait_word(key, 0), 0);
            exit(66);
        }
        assert!(child > 0);
        *pid = child as usize;
        blocked(*pid);
    }
    assert_eq!(wake_word(key + 4, 1), 1);
    blocked(readers[0]);
    assert_eq!(wake_word(key, 1), 1);
    let mut status = 0;
    let first = waitpid(usize::MAX, &mut status) as usize;
    println!(
        "USER ipc fifo registered={},{} first={} status={}",
        readers[1], readers[0], first, status
    );
    assert_eq!(status, 66);
    assert_eq!(first, readers[1]);
    blocked(readers[0]);
    assert_eq!(wake_word(key, 1), 1);
    wait(readers[0], 66);
    assert_eq!(wake_word(key, 1), 0);
    release(key, 1);
}

fn word_detach() {
    let start = map(3, SHARED);
    let key = start + PAGE;
    let child = fork();
    if child == 0 {
        assert_eq!(wait_word(key, 0), EPIPE);
        assert_eq!(load(key), 0);
        exit(62);
    }
    assert!(child > 0);
    blocked(child as usize);
    release(key, 1);
    let replacement = map(1, SHARED);
    assert_eq!(replacement, key);
    assert_eq!(wake_word(replacement, 1), 0);
    wait(child as usize, 62);
    println!(
        "USER ipc word detached={} unmapped=-32 replacement=0",
        child
    );
    release(start, 3);

    let key = map(1, SHARED);
    let parent = getpid() as usize;
    let child = fork();
    if child == 0 {
        blocked(parent);
        exit(63);
    }
    assert!(child > 0);
    assert_eq!(wait_word(key, 0), EPIPE);
    wait(child as usize, 63);
    release(key, 1);
    println!("USER ipc word detached={} exited=-32", child);
}

// Only the middle process and its child own the page. The supervisor
// must not keep an extra mapping alive or consume the orphan's exit.
fn fault_detach() {
    let owner = fork();
    if owner == 0 {
        let key = map(1, SHARED);
        let child = fork();
        if child == 0 {
            let result = wait_word(key, 0);
            assert_eq!(result, EPIPE);
            let pid = getpid() as usize;
            let (info, n) = tasks();
            let me = info[..n].iter().find(|p| p.pid == pid).unwrap();
            assert_eq!(me.parent, 0);
            residency(key, [0]);
            let value = unsafe { word(key) }.load(core::sync::atomic::Ordering::Acquire);
            assert_eq!(value, 77);
            println!(
                "USER ipc orphan={} parent={} wait={} cold=1 value={}",
                pid, me.parent, result, value
            );
            exit(65);
        }
        assert!(child > 0);
        blocked(child as usize);
        // Publish data but never notify. The write fault below is the
        // only way to lose the last peer while this reader is asleep.
        unsafe { word(key) }.store(77, core::sync::atomic::Ordering::Release);
        assert_eq!(unsafe { mprotect(key, PAGE, PROT_READ) }, 0);
        println!(
            "USER ipc owner={} blocked={} address={:#x}",
            getpid(),
            child,
            key
        );
        store(key, 0);
        panic!("read-only store returned");
    }
    assert!(owner > 0);
    zombie(owner as usize);
    for _ in 0..4096 {
        if tasks().1 == 2 {
            wait(owner as usize, -11);
            assert_eq!(tasks().1, 1);
            return;
        }
        yield_now();
    }
    panic!("orphan still present after writer fault")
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
        receive(0, b'R');
        println!("USER ipc exec detached={} waiter=-32 ack=R", getpid());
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
    word_contract();
    word_detach();
    registration_order();
    deadline::check();
    deadline::join();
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
    fault_detach();
    // The task slot can disappear just before the collector drops the
    // last task reference. Allow it to finish, with the same exact baseline.
    let mut after = memory();
    for _ in 0..4096 {
        if after == base {
            break;
        }
        yield_now();
        after = memory();
    }
    println!(
        "USER ipc fault-detach tasks=1 pages={} heap={} data={} tables={}",
        after.0, after.1, after.2, after.3
    );
    assert_eq!(after, base);
    deadline::cycles();
    0
}
