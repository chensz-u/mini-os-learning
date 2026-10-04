#![no_std]
#![no_main]
use mini_user::vm_support::*;
use mini_user::*;
#[repr(align(4096))]
struct Data([usize; 1024]);
static mut DATA: Data = Data([0; 1024]);
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let base = brk(0);
    assert!(base > 0);
    for growth in [0isize, (2 * PAGE) as isize] {
        assert_eq!(sbrk(growth), base);
        let old = brk(0);
        let result = sbrk(-old);
        println!(
            "USER sbrk zero-target growth={} old={} result={} break={}",
            growth,
            old,
            result,
            brk(0)
        );
        assert_eq!(result, EINVAL);
        assert_eq!(brk(0), old);
        assert_eq!(sbrk(0), old);
        if growth != 0 {
            assert_eq!(sbrk(-(PAGE as isize)), old);
            assert_eq!(brk(0), old - PAGE as isize);
            assert_eq!(sbrk(-(PAGE as isize)), old - PAGE as isize);
        }
        assert_eq!(brk(0), base);
    }
    assert_eq!(sbrk(-1), EINVAL);
    assert_eq!(sbrk(isize::MIN), EINVAL);
    assert_eq!(sbrk(isize::MAX), EINVAL);
    assert_eq!(brk(0), base);
    println!("USER sbrk boundaries zero-target=-22 query=ok shrink=ok below=-22 min=-22 max=-22 restored=ok");
    let a = unsafe { core::ptr::addr_of_mut!(DATA.0) as *mut usize };
    unsafe {
        a.write_volatile(41);
        a.add(512).write_volatile(51);
    }
    let before = vmstat();
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        assert_eq!(unsafe { a.read_volatile() }, 41);
        let warm = vmstat();
        unsafe {
            a.write_volatile(42);
            a.write_volatile(43);
        }
        let after = vmstat();
        assert_eq!(after.process_cow_copies - warm.process_cow_copies, 1);
        assert_eq!(unsafe { a.add(512).read_volatile() }, 51);
        return 31;
    }
    let mut status = 0;
    assert_eq!(waitpid(child as usize, &mut status), child);
    assert_eq!(status, 31);
    assert_eq!(unsafe { a.read_volatile() }, 41);
    assert_eq!(vmstat().eager_bytes, before.eager_bytes);
    let warm = vmstat();
    unsafe {
        a.add(512).write_volatile(52);
    }
    let unique = vmstat();
    assert_eq!(unique.process_cow_copies, warm.process_cow_copies);
    assert!(unique.cow_reuses > warm.cow_reuses);
    println!("USER vmcheck cow=isolated repeated=one-copy unique=ok");
    for command in ["cowdemo", "heapdemo", "vmstat"] {
        let c = fork();
        assert!(c >= 0);
        if c == 0 {
            panic!("exec {} returned {}", command, exec(command));
        }
        reap(c, 0);
    }
    let base = sbrk((4 * PAGE) as isize) as usize;
    assert_eq!(vmstat().heap_resident_pages, 0);
    let parent = getpid() as usize;
    let c = fork();
    assert!(c >= 0);
    if c == 0 {
        waiting(parent);
        assert_eq!(vmstat().heap_resident_pages, 0);
        assert_eq!(unsafe { byte(base + 3 * PAGE) }, 0);
        assert_eq!(brk(base + PAGE), (base + PAGE) as isize);
        return 33;
    }
    reap(c, 33);
    assert_eq!(brk(0), (base + 4 * PAGE) as isize);
    let fd = open("vm-data", 512 | 1024 | 2);
    assert_eq!(fd, 3);
    assert_eq!(write(3, b"abcdef"), 6);
    assert_eq!(close(3), 0);
    let fd = open("vm-data", 0);
    assert_eq!(fd, 3);
    let at = base + PAGE - 3;
    assert_eq!(syscall(READ, [3, at, 6]), 6);
    for (i, expected) in b"abcdef".iter().enumerate() {
        assert_eq!(unsafe { byte(at + i) }, *expected);
    }
    assert_eq!(close(3), 0);
    assert_eq!(vmstat().heap_resident_pages, 2);
    // Kernel copyin first reads two reserved pages as zero; fixed file reused.
    let fd = open("vm-zero", 512 | 1024 | 2);
    assert_eq!(fd, 3);
    assert_eq!(syscall(WRITE, [3, base + 3 * PAGE - 2, 4]), 4);
    assert_eq!(close(3), 0);
    assert_eq!(vmstat().heap_resident_pages, 4);
    let c = fork();
    assert!(c >= 0);
    if c == 0 {
        waiting(parent);
        assert_eq!(exec("missing-vm"), ENOENT);
        assert_eq!(brk(0), (base + 4 * PAGE) as isize);
        let f = open("vm-data", 0);
        assert_eq!(f, 3);
        assert_eq!(syscall(READ, [3, at, 6]), 6);
        unsafe {
            put(at, b'X');
        }
        assert_eq!(close(3), 0);
        let mut entries = [TaskInfo::default(); 8];
        assert!(syscall(TASKINFO, [0, entries.as_mut_ptr() as usize, 8]) > 0);
        assert_eq!(syscall(TASKINFO, [0, base + 2 * PAGE, 1]), 1);
        assert_eq!(syscall(MEMINFO, [base + 3 * PAGE, 0, 0]), 0);
        assert_eq!(syscall(READDIR, [0, base + 2 * PAGE, 1]), 1);
        panic!("exec helper returned {}", exec("vm_exec_check"));
    }
    reap(c, 73);
    assert_eq!(unsafe { byte(at) }, b'a');
    assert_eq!(unsafe { byte(base + 2 * PAGE) }, 0);
    assert_eq!(unsafe { byte(base + 3 * PAGE) }, 0);
    assert_eq!(brk(base + PAGE + 7), (base + PAGE + 7) as isize);
    assert_eq!(syscall(WRITE, [1, base + PAGE + 6, 2]), EFAULT);
    assert_eq!(brk(base), base as isize);
    let m = vmstat();
    assert_eq!(syscall(VMSTAT, [0, 32, 1]), EINVAL);
    assert_eq!(
        syscall(VMSTAT, [0, core::mem::size_of::<VmInfo>(), 2]),
        EINVAL
    );
    let guard = fork();
    assert!(guard >= 0);
    if guard == 0 {
        unsafe {
            byte(m.heap_limit);
        }
        return 101;
    }
    reap(guard, -11);
    let c = fork();
    assert!(c >= 0);
    if c == 0 {
        unsafe {
            (main as *mut u8).write_volatile(0);
        }
        return 101;
    }
    reap(c, -11);
    assert_eq!(sbrk((2 * PAGE) as isize), base as isize);
    unsafe {
        put(base, 91);
        put(base + PAGE, 92);
    }
    let mut children = [0isize; 3];
    for (index, slot) in children.iter_mut().enumerate() {
        let c = fork();
        assert!(c >= 0);
        if c == 0 {
            waiting(parent);
            assert_eq!(unsafe { byte(base) }, 91);
            unsafe {
                put(base, (100 + index) as u8);
            }
            return 50 + index as i32;
        }
        *slot = c;
    }
    for (index, c) in children.iter().enumerate() {
        reap(*c, 50 + index as i32);
    }
    assert_eq!(unsafe { byte(base) }, 91);
    let worker = fork();
    assert!(worker >= 0);
    if worker == 0 {
        waiting(parent);
        let mypid = getpid() as usize;
        let orphan = fork();
        assert!(orphan >= 0);
        if orphan != 0 {
            return 48;
        }
        let mut absent = false;
        for _ in 0..64 {
            let mut t = [TaskInfo::default(); 8];
            let n = syscall(TASKINFO, [0, t.as_mut_ptr() as usize, 8]);
            assert!(n > 0);
            if !t[..n as usize]
                .iter()
                .any(|t| t.pid == mypid && t.state != TASK_ZOMBIE)
            {
                absent = true;
                break;
            }
            yield_now();
        }
        assert!(absent);
        assert_eq!(unsafe { byte(base) }, 91);
        unsafe {
            put(base + PAGE, 93);
        }
        println!("USER vmcheck orphan shared=91 write=93 parent-exited=48 exit=49");
        return 49;
    }
    reap(worker, 48);
    let mut alone = false;
    for _ in 0..64 {
        let mut t = [TaskInfo::default(); 8];
        if syscall(TASKINFO, [0, t.as_mut_ptr() as usize, 8]) == 1 {
            alone = true;
            break;
        }
        yield_now();
    }
    assert!(alone);
    assert_eq!(unsafe { byte(base + PAGE) }, 92);
    assert_eq!(brk(base), base as isize);
    println!("USER vmcheck multiple=50,51,52 independent=91 orphan=49 restored=1");
    println!("USER vmcheck lazy-fork=33 copyin-zero=4 cross-read=abcdef copyout=isolated exec=73 bounds=-14 readonly=-11");
    0
}
