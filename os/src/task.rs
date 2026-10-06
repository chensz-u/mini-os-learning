use crate::{println, sbi, CASE};
use core::arch::asm;
include!(concat!(env!("OUT_DIR"), "/apps.rs"));
pub const MAX_TASKS: usize = 8;
pub const APP_BASE: usize = 0x81000000;
pub const APP_SIZE: usize = 0x40000;
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Context {
    pub x: [usize; 32],
    pub status: usize,
    pub pc: usize,
}
impl Context {
    pub const fn zero() -> Self {
        Self {
            x: [0; 32],
            status: 0,
            pc: 0,
        }
    }
}
#[derive(Clone, Copy, PartialEq)]
pub enum State {
    Free,
    Ready,
    Running,
    Waiting,
    Zombie,
}
#[derive(Clone, Copy)]
pub struct WaitCondition {
    pid: usize,
    status: usize,
}
#[derive(Clone, Copy)]
pub struct Name {
    bytes: [u8; 32],
    len: usize,
}
impl Name {
    const fn empty() -> Self {
        Self {
            bytes: [0; 32],
            len: 0,
        }
    }
    fn new(name: &str) -> Self {
        assert!(name.len() <= 27);
        let mut result = Self::empty();
        result.bytes[..name.len()].copy_from_slice(name.as_bytes());
        result.len = name.len();
        result
    }
    pub fn bytes(&self) -> [u8; 32] {
        self.bytes
    }
}
impl core::fmt::Display for Name {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(core::str::from_utf8(&self.bytes[..self.len]).unwrap())
    }
}
pub struct Task {
    pub ctx: Context,
    pub state: State,
    pub name: Name,
    pub base: usize,
    pub exit: i32,
    pub memory: Option<crate::mm::Memory>,
    pub pid: usize,
    pub parent: usize,
    pub orphan: bool,
    pub files: [Option<crate::fd::Entry>; 16],
    pub cwd: Option<alloc::sync::Arc<easy_fs::Inode>>,
    waiting: Option<WaitCondition>,
    pub pending_io: Option<crate::pipe::PendingIo>,
    #[cfg(test_hooks)]
    timer_wait: bool,
}
impl Task {
    const fn empty() -> Self {
        Self {
            ctx: Context::zero(),
            state: State::Free,
            name: Name::empty(),
            base: 0,
            exit: 0,
            memory: None,
            pid: 0,
            parent: 0,
            orphan: false,
            files: [const { None }; 16],
            cwd: None,
            waiting: None,
            pending_io: None,
            #[cfg(test_hooks)]
            timer_wait: false,
        }
    }
}
pub static mut TASKS: [Task; MAX_TASKS] = [const { Task::empty() }; MAX_TASKS];
pub static mut CURRENT: usize = 0;
static mut TICKS: usize = 0;
static mut OBSERVED: bool = false;
static mut NEXT_PID: usize = 1;
static mut INIT_FRAMES: usize = 0;
static mut BENCH_START_HEAP: usize = 0;
pub fn paged() -> bool {
    matches!(
        CASE,
        "T08"
            | "T09"
            | "T10"
            | "T11"
            | "T12"
            | "T13"
            | "T14"
            | "T15"
            | "T16"
            | "T17"
            | "T18"
            | "T19"
            | "T20"
            | "T21"
            | "T22"
            | "T23"
            | "P01"
            | "T28"
            | "T29"
            | "T30"
            | "T31"
            | "T32"
            | "T33"
            | "T34"
            | "T35"
            | "T36"
            | "T37"
            | "T38"
            | "T39"
            | "T40"
            | "T41"
            | "shell"
    )
}

fn word(elf: &[u8], off: usize) -> usize {
    usize::from_le_bytes(elf[off..off + 8].try_into().unwrap())
}
unsafe fn load(elf: &[u8], base: usize) -> Context {
    assert_eq!(&elf[..4], b"\x7fELF");
    core::ptr::write_bytes(base as *mut u8, 0, APP_SIZE);
    let headers = word(elf, 32);
    let size = u16::from_le_bytes(elf[54..56].try_into().unwrap()) as usize;
    let count = u16::from_le_bytes(elf[56..58].try_into().unwrap()) as usize;
    for i in 0..count {
        let p = headers + i * size;
        if u32::from_le_bytes(elf[p..p + 4].try_into().unwrap()) != 1 {
            continue;
        }
        let offset = word(elf, p + 8);
        let address = word(elf, p + 16);
        let file = word(elf, p + 32);
        let mem = word(elf, p + 40);
        assert!(address >= base && address + mem <= base + APP_SIZE - 16384);
        core::ptr::copy_nonoverlapping(
            elf[offset..offset + file].as_ptr(),
            address as *mut u8,
            file,
        );
    }
    asm!("fence.i");
    let mut ctx = Context::zero();
    ctx.pc = word(elf, 24);
    ctx.x[2] = base + APP_SIZE;
    ctx.status = 1 << 5;
    ctx
}
pub fn init() -> ! {
    unsafe {
        if CASE == "T23" {
            BENCH_START_HEAP = crate::mm::memory_info().used;
        }
        for (i, (name, elf)) in APPS.iter().enumerate() {
            if matches!(
                CASE,
                "T10"
                    | "T11"
                    | "T12"
                    | "T13"
                    | "T14"
                    | "T15"
                    | "T16"
                    | "T17"
                    | "T18"
                    | "T19"
                    | "T20"
                    | "T21"
                    | "T22"
                    | "T23"
                    | "T28"
                    | "T29"
                    | "T30"
                    | "T31"
                    | "T32"
                    | "T33"
                    | "T34"
                    | "T35"
                    | "T36"
                    | "T37"
                    | "T38"
                    | "T39"
                    | "T40"
                    | "T41"
                    | "shell"
            ) && i > 0
            {
                break;
            }
            let base = APP_BASE + i * APP_SIZE;
            let (ctx, memory) = if paged() {
                let (mut mem, pc, sp, argv) = if CASE == "T28" {
                    extern "C" {
                        static stext: u8;
                        static srodata: u8;
                        static sheap: u8;
                        static strampoline: u8;
                        static stransition: u8;
                    }
                    let values = [
                        core::ptr::addr_of!(stext) as usize,
                        core::ptr::addr_of!(srodata) as usize,
                        core::ptr::addr_of!(sheap) as usize,
                        core::ptr::addr_of!(strampoline) as usize,
                        core::ptr::addr_of!(stransition) as usize,
                    ]
                    .map(|v| alloc::format!("{:x}", v));
                    crate::mm::Memory::from_elf(
                        elf,
                        &[
                            name, &values[0], &values[1], &values[2], &values[3], &values[4],
                        ],
                    )
                } else {
                    crate::mm::Memory::from_elf(elf, &[name])
                }
                .expect("load initial ELF");
                if CASE == "T09" && i == 0 {
                    mem.map_data_page(0x400000).unwrap();
                }
                let mut ctx = Context::zero();
                ctx.pc = pc;
                ctx.x[2] = sp;
                ctx.x[10] = if CASE == "T28" { 6 } else { 1 };
                ctx.x[11] = argv;
                ctx.status = 1 << 5;
                (ctx, Some(mem))
            } else {
                (load(elf, base), None)
            };
            TASKS[i] = Task {
                ctx,
                state: State::Ready,
                name: Name::new(name),
                base,
                exit: 0,
                memory,
                pid: NEXT_PID,
                parent: 0,
                orphan: false,
                files: crate::fd::Entry::standard(),
                cwd: crate::fs::mounted_root(),
                waiting: None,
                pending_io: None,
                #[cfg(test_hooks)]
                timer_wait: false,
            };
            NEXT_PID += 1;
        }
        INIT_FRAMES = crate::mm::frame_count();
        if CASE == "T07" || (paged() && !matches!(CASE, "T09" | "P01")) {
            arm_timer();
            asm!("csrs sie, {}", in(reg) 1usize<<5);
        }
        CURRENT = 0;
        TASKS[0].state = State::Running;
        if let Some(mem) = &TASKS[0].memory {
            mem.audit_user();
            println!("[umap] verified supervisor_pages=2 global_transition=1 broad_ram=0 mmio=0");
        }
        activate(0);
        extern "C" {
            fn enter_user(ctx: *const Context) -> !;
        }
        if !paged() {
            extern "C" {
                fn legacy_enter_user(ctx: *const Context) -> !;
            }
            legacy_enter_user(core::ptr::addr_of!(TASKS[0].ctx))
        }
        enter_user(core::ptr::addr_of!(TASKS[0].ctx))
    }
}
pub unsafe fn next(rotate: bool) -> *const Context {
    crate::mm::kernel::assert_active();
    if TASKS[CURRENT].state == State::Running {
        TASKS[CURRENT].state = State::Ready;
    }
    let start = if rotate { CURRENT + 1 } else { CURRENT };
    loop {
        complete_waits();
        for n in 0..MAX_TASKS {
            let index = (start + n) % MAX_TASKS;
            if TASKS[index].state == State::Ready {
                CURRENT = index;
                TASKS[index].state = State::Running;
                activate(index);
                return core::ptr::addr_of!(TASKS[index].ctx);
            }
        }
        if (0..MAX_TASKS).any(|i| TASKS[i].state == State::Waiting) {
            // Shared trap stack has no suspended task call frames. Stay kernel Sv39/SIE=0;
            // WFI may return spuriously, so explicitly poll the pending timer bit.
            crate::mm::kernel::assert_active();
            println!("[idle] kernel satp={:#x}", crate::mm::kernel::current());
            println!("[idle] waiting for event");
            arm_timer();
            asm!("csrs sie, {}", in(reg) 1usize << 5);
            loop {
                asm!("wfi");
                let pending: usize;
                asm!("csrr {}, sip", out(reg) pending);
                if pending & (1 << 5) != 0 {
                    break;
                }
            }
            tick();
            #[cfg(test_hooks)]
            for index in 0..MAX_TASKS {
                if TASKS[index].timer_wait {
                    TASKS[index].timer_wait = false;
                    TASKS[index].ctx.x[10] = 0;
                    TASKS[index].state = State::Ready;
                    println!("[idle] timer event resumed");
                }
            }
            continue;
        }
        if paged() {
            assert_eq!(crate::mm::frame_count(), crate::mm::kernel::baseline());
            crate::mm::kernel::assert_active();
            assert_eq!(
                crate::mm::fork_snapshot().0,
                0,
                "all user data pages reclaimed"
            );
            println!(
                "[resource] resident frames={} user=0 temporary=0 satp={:#x}",
                crate::mm::kernel::baseline(),
                crate::mm::kernel::current()
            );
            println!("[resource] all user frames reclaimed");
            if CASE == "T23" {
                let used = crate::mm::memory_info().used;
                let baseline = BENCH_START_HEAP;
                assert_eq!(used, baseline);
                assert_eq!(crate::mm::fork_snapshot().0, 0);
                println!(
                    "[resource] vmbench frames={} data=0 heap={} baseline={}",
                    crate::mm::kernel::baseline(),
                    used,
                    baseline
                );
            }
        }
        #[cfg(switch_probe)]
        crate::trap::summary();
        crate::fs::prune();
        crate::fs::sync();
        println!("RESULT {} complete", CASE);
        sbi::shutdown()
    }
}
unsafe fn activate(index: usize) {
    if let Some(mem) = &TASKS[index].memory {
        mem.activate();
    } else {
        assert!(!paged(), "paged task must own its address space");
        crate::mm::bare();
    }
}
pub unsafe fn exit_current(code: i32) {
    #[cfg(pipe_probe)]
    crate::pipe::cancel_test_owner(TASKS[CURRENT].pid);
    #[cfg(frame_audit)]
    crate::frame_audit::exiting(TASKS[CURRENT].pid);
    TASKS[CURRENT].exit = code;
    TASKS[CURRENT].state = State::Zombie;
    TASKS[CURRENT].memory.take();
    TASKS[CURRENT].pending_io = None;
    TASKS[CURRENT].files.fill(None);
    TASKS[CURRENT].cwd.take();
    #[cfg(directory_probe)]
    crate::directory_probe::clear_task(TASKS[CURRENT].pid);
    crate::fs::prune();
    println!("[task] {} exit={}", TASKS[CURRENT].name, code);
    let pid = TASKS[CURRENT].pid;
    for index in 0..MAX_TASKS {
        if TASKS[index].parent == pid {
            TASKS[index].parent = 0;
            TASKS[index].orphan = true;
            if TASKS[index].state == State::Zombie {
                TASKS[index] = Task::empty();
            }
        }
    }
    let parent = TASKS[CURRENT].parent;
    if TASKS[CURRENT].orphan
        || (parent != 0
            && !(0..MAX_TASKS).any(|i| {
                TASKS[i].pid == parent
                    && matches!(
                        TASKS[i].state,
                        State::Ready | State::Running | State::Waiting
                    )
            }))
    {
        TASKS[CURRENT] = Task::empty();
    }
}
pub unsafe fn fork_current() -> isize {
    let Some(index) = (0..MAX_TASKS).find(|&i| TASKS[i].state == State::Free) else {
        return mini_abi::EAGAIN;
    };
    let files = TASKS[CURRENT].files.clone();
    let Some(mem) = TASKS[CURRENT].memory.as_mut() else {
        return mini_abi::ENOSYS;
    };
    let before = crate::mm::fork_snapshot();
    let Ok(memory) = (if crate::FORK_EAGER {
        mem.clone_eager()
    } else {
        mem.clone_cow()
    }) else {
        return mini_abi::ENOMEM;
    };
    crate::mm::fork_committed(before);
    let mut ctx = TASKS[CURRENT].ctx;
    ctx.x[10] = 0;
    let pid = NEXT_PID;
    NEXT_PID += 1;
    TASKS[index] = Task {
        ctx,
        state: State::Ready,
        name: TASKS[CURRENT].name,
        base: 0,
        exit: 0,
        memory: Some(memory),
        pid,
        parent: TASKS[CURRENT].pid,
        orphan: false,
        files,
        cwd: TASKS[CURRENT].cwd.clone(),
        waiting: None,
        pending_io: None,
        #[cfg(test_hooks)]
        timer_wait: false,
    };
    pid as isize
}
pub unsafe fn exec_current(command: &str) -> isize {
    let Ok(parsed) = learning_core::command::Command::parse(command) else {
        return mini_abi::EINVAL;
    };
    let storage = parsed.args();
    exec_current_args(&storage[..parsed.len()])
}
pub unsafe fn exec_current_args(args: &[&str]) -> isize {
    let Some(&name) = args.first() else {
        return mini_abi::EINVAL;
    };
    if name.len() > 255 {
        return mini_abi::ENAMETOOLONG;
    }
    if name.is_empty() {
        return mini_abi::EINVAL;
    }
    let disk_program;
    let bytes = if matches!(
        CASE,
        "T11"
            | "T12"
            | "T13"
            | "T15"
            | "T16"
            | "T18"
            | "T19"
            | "T20"
            | "T21"
            | "T22"
            | "T29"
            | "T30"
            | "T31"
            | "T32"
            | "T33"
            | "T34"
            | "T35"
            | "T36"
            | "T37"
            | "T38"
            | "T39"
            | "T40"
            | "T41"
            | "shell"
    ) {
        let cwd = match TASKS[CURRENT].cwd.clone() {
            Some(cwd) => cwd,
            None => return mini_abi::ENOENT,
        };
        let program = match crate::fs::read_program_at(&cwd, name) {
            Ok(p) => p,
            Err(e) => return e,
        };
        disk_program = program;
        &disk_program[..]
    } else {
        let Some((_, bytes)) = APPS.iter().find(|(n, _)| *n == name) else {
            return mini_abi::ENOENT;
        };
        *bytes
    };
    let (memory, pc, sp, argv) = match crate::mm::Memory::from_elf(bytes, args) {
        Ok(m) => m,
        Err(e) => return e,
    };
    let mut ctx = Context::zero();
    ctx.pc = pc;
    ctx.x[2] = sp;
    ctx.x[10] = args.len();
    ctx.x[11] = argv;
    ctx.status = 1 << 5;
    TASKS[CURRENT].memory = Some(memory);
    TASKS[CURRENT].ctx = ctx;
    TASKS[CURRENT].name = Name::new(name.rsplit('/').next().unwrap_or(name));
    0
}
pub unsafe fn wait_current(pid: usize, status: usize) -> isize {
    reap(CURRENT, pid, status)
}
unsafe fn reap(caller: usize, pid: usize, status: usize) -> isize {
    let parent = TASKS[caller].pid;
    let matches = |i: usize| {
        TASKS[i].state != State::Free
            && TASKS[i].parent == parent
            && (pid == usize::MAX || TASKS[i].pid == pid)
    };
    if !(0..MAX_TASKS).any(matches) {
        return mini_abi::ECHILD;
    }
    let Some(index) = (0..MAX_TASKS).find(|&i| matches(i) && TASKS[i].state == State::Zombie)
    else {
        return mini_abi::EAGAIN;
    };
    let Some(mem) = TASKS[caller].memory.as_mut() else {
        return mini_abi::ENOSYS;
    };
    #[cfg(test_hooks)]
    if crate::test_hooks::writeback() {
        return mini_abi::EFAULT;
    }
    if let Err(error) = mem.copy_out(status, &TASKS[index].exit.to_le_bytes()) {
        return error;
    }
    let result = TASKS[index].pid;
    TASKS[index] = Task::empty();
    if CASE == "T10" {
        let frames = crate::mm::frame_count();
        let baseline = INIT_FRAMES;
        assert_eq!(frames, baseline);
        println!("[resource] baseline restored frames={}", frames);
    }
    result as isize
}
pub unsafe fn wait_blocking(pid: usize, status: usize) -> isize {
    // First detect ECHILD; validate even when the child has not exited.
    let parent = TASKS[CURRENT].pid;
    if !(0..MAX_TASKS).any(|i| {
        TASKS[i].state != State::Free
            && TASKS[i].parent == parent
            && (pid == usize::MAX || TASKS[i].pid == pid)
    }) {
        return mini_abi::ECHILD;
    }
    let Some(mem) = &TASKS[CURRENT].memory else {
        return mini_abi::ENOSYS;
    };
    if !mem.valid(status, 4, true) {
        return mini_abi::EFAULT;
    }
    let result = wait_current(pid, status);
    if result != mini_abi::EAGAIN {
        return result;
    }
    TASKS[CURRENT].waiting = Some(WaitCondition { pid, status });
    TASKS[CURRENT].state = State::Waiting;
    if matches!(CASE, "T17" | "T29" | "T36" | "T39") {
        println!("[wait] parked parent={} child={}", parent, pid);
    }
    0 // Internal placeholder; trap must not overwrite the deferred return value.
}
unsafe fn complete_waits() {
    crate::pipe::complete_waiters();
    for caller in 0..MAX_TASKS {
        if TASKS[caller].state != State::Waiting {
            continue;
        }
        let Some(condition) = TASKS[caller].waiting else {
            continue;
        };
        let result = reap(caller, condition.pid, condition.status);
        if result == mini_abi::EAGAIN {
            continue;
        }
        TASKS[caller].waiting = None;
        TASKS[caller].ctx.x[10] = result as usize;
        TASKS[caller].state = State::Ready;
        if matches!(CASE, "T17" | "T29" | "T36" | "T39") {
            println!(
                "[wait] resumed parent={} result={}",
                TASKS[caller].pid, result
            );
        }
    }
}
#[cfg(test_hooks)]
pub unsafe fn wait_test_timer() {
    TASKS[CURRENT].state = State::Waiting;
    TASKS[CURRENT].timer_wait = true;
}
pub fn arm_timer() {
    let time: usize;
    unsafe {
        asm!("rdtime {}", out(reg) time);
    }
    sbi::call(0, time + 100000, 0, 0);
}
pub unsafe fn tick() {
    TICKS += 1;
    arm_timer();
    let ticks = TICKS;
    #[cfg(timer_probe)]
    if ticks <= 3 {
        println!("[timer] tick={}", ticks);
    }
    if CASE == "T07"
        && ticks >= 3
        && !OBSERVED
        && TASKS[1].state == State::Zombie
        && TASKS[1].exit == 0
    {
        OBSERVED = true;
        println!("RESULT T07 observed");
    }
}

/// Normal shutdown releases every task's handles before flushing disk caches.
pub unsafe fn close_all_files() {
    for index in 0..MAX_TASKS {
        TASKS[index].files.fill(None);
        TASKS[index].cwd.take();
        #[cfg(directory_probe)]
        crate::directory_probe::clear_task(TASKS[index].pid);
    }
    crate::fs::prune();
}

/// Only live tasks own busy cwd references; temporary filesystem Arcs do not.
pub unsafe fn cwd_users(inode: u32) -> usize {
    (0..MAX_TASKS)
        .filter(|&index| {
            matches!(
                TASKS[index].state,
                State::Ready | State::Running | State::Waiting
            ) && TASKS[index]
                .cwd
                .as_ref()
                .is_some_and(|cwd| cwd.inode_id() == inode)
        })
        .count()
}
