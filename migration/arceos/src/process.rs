//! Bounded single-threaded processes on ArceOS tasks, with transactional COW fork.
use crate::{
    memory::UserMemory,
    userspace::{self, Completion},
};
use axhal::{context::TrapFrame, paging::MappingFlags, time::monotonic_time_nanos as now};
#[cfg(feature = "allocation-audit")]
use core::sync::atomic::Ordering;
use kspin::SpinNoIrq;
use std::{println, sync::Arc};

mod fd;
mod mapping;
mod timer;
mod word;
pub(crate) use crate::memory::memory_error;
pub(crate) use timer::init_timer;
#[cfg(feature = "disk-shell")]
mod filesystem;
#[cfg(feature = "disk-shell")]
pub(crate) use filesystem::read_program;
const CAPACITY: usize = 8;
pub const FORK_MODE: &str = if cfg!(feature = "eager-fork") {
    "eager"
} else {
    "cow"
};
pub(crate) fn program_name(path: &str) -> [u8; 32] {
    let name = path.rsplit('/').next().unwrap_or(path);
    // Executable components are at most 27 ASCII bytes in the MiniOS disk format.
    let mut bytes = [0; 32];
    for (dest, src) in bytes.iter_mut().zip(name.bytes()) {
        *dest = src;
    }
    bytes
}

enum State {
    Running,
    Waiting,
    WaitingChild {
        target: usize,
        deadline: Option<u64>,
    },
    Zombie,
}

struct Process {
    name: [u8; 32],
    pid: usize,
    parent: usize,
    state: State,
    task: axtask::AxTaskWeak,
    blocked_observed: bool,
    resources: Option<Resources>,
    completion: Arc<Completion>,
}

// A zombie is waitable but owns no user address space, descriptors or cwd.
// Only the current task's syscall/trap path may assume these are live.
struct Resources {
    space: UserMemory,
    files: fd::Table,
    #[cfg(feature = "disk-shell")]
    cwd: Arc<easy_fs::Inode>,
}

impl Process {
    fn matches_child(&self, parent: usize, target: usize) -> bool {
        self.parent == parent && (target == usize::MAX || self.pid == target)
    }

    fn live(&self) -> &Resources {
        self.resources.as_ref().expect("running process")
    }

    fn live_mut(&mut self) -> &mut Resources {
        self.resources.as_mut().expect("running process")
    }
}

struct ProcessTable {
    slots: [Option<Process>; CAPACITY],
}

impl ProcessTable {
    fn current(&self, pid: usize) -> &Process {
        self.get(pid).expect("current process")
    }

    fn current_mut(&mut self, pid: usize) -> &mut Process {
        self.get_mut(pid).expect("current process")
    }

    fn position(&self, matches: impl Fn(&Process) -> bool) -> Option<usize> {
        self.slots
            .iter()
            .position(|p| p.as_ref().is_some_and(&matches))
    }

    fn get(&self, pid: usize) -> Option<&Process> {
        self.slots.iter().flatten().find(|p| p.pid == pid)
    }

    fn get_mut(&mut self, pid: usize) -> Option<&mut Process> {
        self.slots.iter_mut().flatten().find(|p| p.pid == pid)
    }
}

static TABLE: SpinNoIrq<ProcessTable> = SpinNoIrq::new(ProcessTable {
    slots: [const { None }; CAPACITY],
});
// A single-threaded process can wait on a word or a child, never both.
// Its slot stays occupied until the wait returns.
static WAITERS: [axtask::WaitQueue; CAPACITY] = [const { axtask::WaitQueue::new() }; CAPACITY];

fn notify(selected: [bool; CAPACITY]) {
    // wait_until takes the queue lock first. Release TABLE / PENDING before notifying.
    for (queue, ready) in WAITERS.iter().zip(selected) {
        if ready {
            queue.notify_one(false);
        }
    }
}

pub(crate) fn with_memory<T>(
    pid: usize,
    action: impl FnOnce(&mut UserMemory) -> Result<T, isize>,
) -> Result<T, isize> {
    let mut table = TABLE.lock();
    let process = table.get_mut(pid).ok_or(mini_abi::ENOSYS)?;
    action(&mut process.live_mut().space)
}

/// Copy input without exposing the process table or permitting supervisor pages.
pub(crate) fn read_user(pid: usize, address: usize, bytes: &mut [u8]) -> Result<(), isize> {
    with_memory(pid, |space| {
        space.read_user(address, bytes).map_err(memory_error)
    })
}

/// Flush old shared mappings before the irreversible root switch.
pub(crate) fn commit_image(
    pid: usize,
    prepared: crate::exec::PreparedProgram,
    frame: &mut TrapFrame,
) -> Result<(usize, usize), isize> {
    let _guard = kernel_guard::NoPreemptIrqSave::new();
    let mut table = TABLE.lock();
    #[cfg(feature = "disk-shell")]
    {
        let result = table.current(pid).live().space.flush_mappings();
        table.rearm();
        result?;
    }
    let process = table.current_mut(pid);
    let old_root = process.live().space.page_table_root();
    let new_root = prepared.space.page_table_root();
    let old = core::mem::replace(&mut process.live_mut().space, prepared.space);
    process.name = prepared.name;
    unsafe {
        axtask::replace_current_page_table(new_root);
    }
    userspace::sync_user_instructions();
    *frame = prepared.frame;
    drop(table);
    fd::release(old);
    word::after_detach();
    Ok((old_root.as_usize(), new_root.as_usize()))
}

#[cfg(feature = "allocation-audit")]
pub(crate) fn memory_state(pid: usize) -> (memory_addr::PhysAddr, usize) {
    let table = TABLE.lock();
    let root = table.current(pid).live().space.page_table_root();
    (root, table.slots.iter().flatten().count())
}

pub fn is_root(pid: usize) -> bool {
    TABLE.lock().get(pid).is_some_and(|p| p.parent == 0)
}

pub fn contains(pid: usize) -> bool {
    TABLE.lock().get(pid).is_some()
}

pub fn exited(pid: usize, status: i32) {
    let _guard = kernel_guard::NoPreemptIrqSave::new();
    let mut released = None;
    let mut table = TABLE.lock();
    if let Some(p) = table.get_mut(pid) {
        #[cfg(feature = "disk-shell")]
        if let Err(error) = p.live().space.flush_on_exit() {
            println!("MINIOS ARCEOS exit writeback pid={pid} error={error}");
            crate::storage::FileMapping::defer_error();
        }
        // The trap handler runs on the task's kernel stack. Switch both the
        // active root and the saved context before retiring the user tables.
        // SAFETY: the global kernel address space owns these mappings for
        // the entire boot. All registered tasks exit through their own trap.
        assert_eq!(pid, axtask::current().id().as_u64() as usize);
        let kernel = axmm::kernel_aspace().lock().page_table_root();
        unsafe { axtask::replace_current_page_table(kernel) };
        released = p.resources.take();
        p.state = State::Zombie;
        println!("MINIOS ARCEOS process exit pid={pid} status={status}");
        for child in table.slots.iter_mut().flatten().filter(|p| p.parent == pid) {
            child.parent = usize::MAX;
        }
    }
    #[cfg(feature = "disk-shell")]
    table.rearm();
    drop(table);
    fd::release(released);
    word::after_detach();
    collect_orphans();
}

fn collect_orphans() {
    loop {
        let retired = {
            let mut table = TABLE.lock();
            let slot = table.position(|p| p.parent == usize::MAX && p.completion.is_reaped());
            slot.and_then(|i| table.slots[i].take())
        };
        let Some(p) = retired else {
            break;
        };
        println!(
            "MINIOS ARCEOS process orphan-reaped pid={} status={}",
            p.pid,
            p.completion.status()
        );
        drop(p);
    }
}

// Only task destruction publishes a collectable child. Exit alone is too early.
pub fn reaped(pid: usize) {
    // Keep the chosen slot stable across unlock and notification.
    let _guard = kernel_guard::NoPreemptIrqSave::new();
    let table = TABLE.lock();
    let Some(child) = table.get(pid) else { return };
    if child.parent == usize::MAX {
        drop(table);
        collect_orphans();
        return;
    }
    let parent = table.position(
        |p| matches!(p.state, State::WaitingChild { target, .. } if child.matches_child(p.pid, target)),
    );
    drop(table);
    if let Some(slot) = parent {
        WAITERS[slot].notify_one(false);
    }
}

fn fork(pid: usize, frame: &TrapFrame) -> isize {
    let _guard = kernel_guard::NoPreemptIrqSave::new();
    let table = TABLE.lock();
    let Some(slot) = table.slots.iter().position(Option::is_none) else {
        println!("MINIOS ARCEOS process fork-rejected parent={pid} error=-11 slots=8");
        return mini_abi::EAGAIN;
    };
    let parent = table.current(pid);
    let name = parent.name;
    let parent = parent.live();
    let prepared = if cfg!(feature = "eager-fork") {
        parent.space.try_clone_eager()
    } else {
        parent.space.try_clone()
    };
    let space = match prepared {
        Ok(s) => s,
        Err(_) => return mini_abi::ENOMEM,
    };
    let files = parent.files.clone();
    #[cfg(feature = "disk-shell")]
    let cwd = parent.cwd.clone();
    drop(table);
    let mut child_frame = *frame;
    child_frame.sepc += 4;
    child_frame.regs.a0 = 0;
    let (task, completion, child) =
        match userspace::prepare_task(&space, 0, None, Some(&child_frame)) {
            Ok(t) => t,
            Err(_) => return mini_abi::ENOMEM,
        };
    let mut table = TABLE.lock();
    if !cfg!(feature = "eager-fork") {
        table.current_mut(pid).live_mut().space.commit_cow();
    }
    space.committed_fork(cfg!(feature = "eager-fork"));
    table.slots[slot] = Some(Process {
        name,
        pid: child,
        parent: pid,
        state: State::Running,
        task: Arc::downgrade(&task),
        blocked_observed: false,
        resources: Some(Resources {
            space,
            files,
            #[cfg(feature = "disk-shell")]
            cwd,
        }),
        completion,
    });
    drop(table);
    println!("MINIOS ARCEOS process fork parent={pid} child={child} mode={FORK_MODE}");
    axtask::spawn_prepared(task);
    child as isize
}

pub(crate) fn wait_io(pid: usize, queue: &axtask::WaitQueue, ready: impl Fn() -> bool) {
    let set_state = |state| TABLE.lock().current_mut(pid).state = state;
    set_state(State::Waiting);
    queue.wait_until(ready);
    set_state(State::Running);
}

enum Wait {
    Poll,
    Block,
    Until(u64),
}

fn wait(pid: usize, requested: usize, status: usize, mode: Wait) -> isize {
    let matches = |p: &Process| p.matches_child(pid, requested);
    let ready = |p: &Process| matches(p) && p.completion.is_reaped();
    let mut table = TABLE.lock();
    if table.position(matches).is_none() {
        return mini_abi::ECHILD;
    }
    // A blocked single-threaded parent cannot change its mappings or lose its slot.
    let caller = table.position(|p| p.pid == pid).expect("current process");
    let parent = table.slots[caller].as_ref().unwrap();
    if !parent
        .live()
        .space
        .can_access(status, 4, MappingFlags::USER | MappingFlags::WRITE)
    {
        println!("MINIOS ARCEOS process wait-rejected parent={pid} target={requested} error=-14");
        return mini_abi::EFAULT;
    }

    let slot = loop {
        // A completed child wins even at the deadline.
        if let Some(slot) = table.position(ready) {
            break slot;
        }
        let deadline = match mode {
            Wait::Poll => return mini_abi::EAGAIN,
            Wait::Block => None,
            Wait::Until(at) if now() >= at => return mini_abi::ETIMEDOUT,
            Wait::Until(at) => Some(at),
        };
        table.slots[caller].as_mut().unwrap().state = State::WaitingChild {
            target: requested,
            deadline,
        };
        println!("MINIOS ARCEOS process parked parent={pid} target={requested}");
        drop(table);
        // Either event can arrive between unlocking the table and joining the queue.
        WAITERS[caller].wait_until(|| {
            TABLE.lock().position(ready).is_some() || deadline.is_some_and(|at| now() >= at)
        });
        table = TABLE.lock();
        table.slots[caller].as_mut().unwrap().state = State::Running;
    };

    let child = table.slots[slot].as_ref().unwrap();
    let child_pid = child.pid;
    let value = child.completion.status();
    let space = &mut table.slots[caller].as_mut().unwrap().live_mut().space;
    let bytes = value.to_le_bytes();
    #[cfg(feature = "allocation-audit")]
    let injected = crate::heap_audit::wait(space, pid, status, &bytes)
        .or_else(|| crate::cow::audit_write(space, status, Some(&bytes)));
    #[cfg(not(feature = "allocation-audit"))]
    let injected: Option<axerrno::AxResult<()>> = None;
    if let Err(error) = injected.unwrap_or_else(|| space.write_user(status.into(), &bytes)) {
        let error = memory_error(error);
        println!(
            "MINIOS ARCEOS process wait-failed parent={pid} child={child_pid} error={error} zombie=preserved"
        );
        return error;
    }
    let child = table.slots[slot].take().unwrap();
    drop(table);
    println!("MINIOS ARCEOS process waited parent={pid} child={child_pid} status={value}");
    drop(child);
    child_pid as isize
}

fn taskinfo(pid: usize, start: usize, buffer: usize, capacity: usize) -> isize {
    if capacity > CAPACITY {
        return mini_abi::EINVAL;
    }
    let mut table = TABLE.lock();
    let parent = table.current(pid);
    if !parent.live().space.can_access(
        buffer,
        capacity * 56,
        MappingFlags::USER | MappingFlags::WRITE,
    ) {
        return mini_abi::EFAULT;
    }
    let mut bytes = [0u8; CAPACITY * 56];
    let mut count = 0;
    for p in table.slots.iter_mut().skip(start).flatten().take(capacity) {
        let state = match p.state {
            State::Zombie => mini_abi::TASK_ZOMBIE,
            State::Waiting | State::WaitingChild { .. }
                if p.task.upgrade().is_some_and(|task| task.is_blocked()) =>
            {
                p.blocked_observed = true;
                mini_abi::TASK_WAITING
            }
            _ if p.pid == pid => mini_abi::TASK_RUNNING,
            // Only the syscall caller is running on this hart.
            _ => mini_abi::TASK_READY,
        };
        // The scheduler distinguishes an orphan from init internally. The MiniOS
        // TASKINFO ABI reports parent PID zero for both.
        let parent_pid = if p.parent == usize::MAX { 0 } else { p.parent };
        for (index, value) in [p.pid, parent_pid, state].into_iter().enumerate() {
            bytes[count * 56 + index * 8..count * 56 + index * 8 + 8]
                .copy_from_slice(&value.to_le_bytes());
        }
        bytes[count * 56 + 24..count * 56 + 56].copy_from_slice(&p.name);
        count += 1;
    }
    let parent = table.current_mut(pid);
    if let Err(error) = parent
        .live_mut()
        .space
        .write_user(buffer.into(), &bytes[..count * 56])
    {
        return memory_error(error);
    }
    count as isize
}

pub fn cow_fault(
    pid: usize,
    address: usize,
    access: MappingFlags,
) -> Result<bool, axerrno::AxError> {
    let mut table = TABLE.lock();
    let Some(process) = table.get_mut(pid) else {
        return Ok(false);
    };
    #[cfg(feature = "allocation-audit")]
    let parent = process.parent;
    let space = &mut process.live_mut().space;
    #[cfg(feature = "allocation-audit")]
    if access == (MappingFlags::USER | MappingFlags::WRITE) {
        if let Some(result) = crate::heap_audit::fault(space, parent, address, access) {
            return result;
        }
        if let Some(result) = crate::cow::audit_write(space, address, None) {
            return result.map(|_| true);
        }
    }
    space.cow_fault(address, access)
}

pub fn syscall(pid: usize, frame: &TrapFrame, number: usize) -> isize {
    let (a0, a1, a2) = (frame.regs.a0, frame.regs.a1, frame.regs.a2);
    match number {
        #[cfg(feature = "user-shell")]
        mini_abi::READ_WAIT => fd::io(pid, number, a0, a1, a2),
        mini_abi::WRITE | mini_abi::READ => fd::io(pid, number, a0, a1, a2),
        #[cfg(feature = "disk-shell")]
        mini_abi::OPEN
        | mini_abi::UNLINK
        | mini_abi::MKDIR
        | mini_abi::RMDIR
        | mini_abi::CHDIR
        | mini_abi::GETCWD
        | mini_abi::READDIRAT
        | mini_abi::READDIR
        | mini_abi::FSTAT
        | mini_abi::FSYNC
        | mini_abi::STATFS => filesystem::dispatch(pid, number, [a0, a1, a2]).unwrap_or_else(|e| e),
        #[cfg(feature = "disk-io-audit")]
        1101 if [a0, a1, a2] == [2, 0, 0] => crate::pipe::active(),
        mini_abi::WAIT_WORD | mini_abi::WAKE_WORD if a2 != 0 => mini_abi::EINVAL,
        mini_abi::MONOTONIC_NS => {
            if [a0, a1, a2] != [0; 3] {
                return mini_abi::EINVAL;
            }
            isize::try_from(now()).unwrap_or(mini_abi::ERANGE)
        }
        mini_abi::WAIT_WORD | mini_abi::WAIT_WORD_UNTIL => {
            let until = (number == mini_abi::WAIT_WORD_UNTIL).then_some(a2);
            word::wait(pid, a0, a1, until).unwrap_or_else(|e| e)
        }
        mini_abi::WAKE_WORD => word::wake(pid, a0, a1).unwrap_or_else(|e| e),
        mini_abi::PIPE => fd::pipe(pid, a0),
        mini_abi::CLOSE => fd::close(pid, a0),
        mini_abi::DUP2 => fd::dup2(pid, a0, a1),
        mini_abi::MMAP
        | mini_abi::MSYNC
        | mini_abi::MUNMAP
        | mini_abi::MINCORE
        | mini_abi::MPROTECT
        | mini_abi::MADVISE => mapping::dispatch(pid, frame, number).unwrap_or_else(|errno| errno),
        mini_abi::BRK => TABLE.lock().current_mut(pid).live_mut().space.brk(a0),
        mini_abi::FORK => {
            #[cfg(feature = "allocation-audit")]
            if let Some(result) = audit_fork(pid, frame) {
                return result;
            }
            fork(pid, frame)
        }
        mini_abi::WAITPID | mini_abi::WAITPID_BLOCK | mini_abi::WAITPID_UNTIL => {
            let mode = match number {
                mini_abi::WAITPID => Wait::Poll,
                mini_abi::WAITPID_BLOCK => Wait::Block,
                _ if a2 <= isize::MAX as usize => Wait::Until(a2 as u64),
                _ => return mini_abi::EINVAL,
            };
            wait(pid, a0, a1, mode)
        }
        mini_abi::VMSTAT => {
            if a1 != core::mem::size_of::<mini_abi::VmInfo>() || a2 != 1 {
                return mini_abi::EINVAL;
            }
            let mut table = TABLE.lock();
            let p = table.current_mut(pid).live_mut();
            #[cfg(feature = "allocation-audit")]
            if let Some(result) = crate::heap_audit::vmstat(&mut p.space, pid, a0) {
                return result.map_or_else(memory_error, |_| 0);
            }
            p.space.copy_vm_info(a0).map_or_else(memory_error, |_| 0)
        }
        mini_abi::MEMINFO => with_memory(pid, |space| {
            let allocator = axalloc::global_allocator();
            space.prepare_write(a0, 32).map_err(memory_error)?;
            let used = allocator.used_bytes();
            let fields = [
                used + allocator.available_bytes(),
                used,
                allocator.used_pages(),
                CAPACITY,
            ];
            let mut bytes = [0u8; 32];
            for (chunk, field) in bytes.chunks_exact_mut(8).zip(fields) {
                chunk.copy_from_slice(&field.to_le_bytes());
            }
            space.write_user(a0.into(), &bytes).map_err(memory_error)?;
            Ok(0)
        })
        .unwrap_or_else(|e| e),
        mini_abi::TASKINFO => taskinfo(pid, a0, a1, a2),
        mini_abi::YIELD => {
            axtask::yield_now();
            0
        }
        mini_abi::GETPID => pid as isize,
        _ => mini_abi::ENOSYS,
    }
}

pub(crate) fn run(case: &str, image: &[u8]) {
    run_with_argument(case, image, None);
}

pub(crate) fn supervise(
    case: &str,
    program: userspace::LoadedProgram,
    argument: Option<usize>,
) -> Result<(usize, i32, bool), isize> {
    let userspace::LoadedProgram { space, entry } = program;
    let (task, completion, pid) =
        userspace::prepare_task(&space, entry, argument, None).map_err(memory_error)?;
    #[cfg(feature = "allocation-audit")]
    crate::heap_audit::bind(case, pid);
    println!("MINIOS ARCEOS process launch case={case} pid={pid}");
    {
        let _guard = kernel_guard::NoPreemptIrqSave::new();
        let mut table = TABLE.lock();
        assert!(table.slots.iter().all(Option::is_none));
        table.slots[0] = Some(Process {
            name: program_name(case),
            pid,
            parent: 0,
            state: State::Running,
            task: Arc::downgrade(&task),
            blocked_observed: false,
            resources: Some(Resources {
                space,
                files: fd::standard(),
                #[cfg(feature = "disk-shell")]
                cwd: crate::storage::root(),
            }),
            completion: completion.clone(),
        });
        drop(table);
        axtask::spawn_prepared(task);
    }
    let status = completion.wait();
    let root = TABLE.lock().slots[0].take().unwrap();
    assert_eq!(root.pid, pid);
    Ok((pid, status, root.blocked_observed))
}

pub(crate) fn run_with_argument(case: &str, image: &[u8], argument: Option<usize>) {
    let program = userspace::LoadedProgram::from_elf(image).expect("load test program");
    let (pid, status, blocked) = supervise(case, program, argument).expect("start test task");
    assert_eq!(status, 23, "process program {case}");
    assert_eq!(blocked, !matches!(case, "preexited" | "orphan"));
    for _ in 0..10000 {
        if TABLE.lock().slots.iter().all(Option::is_none) {
            println!(
                "MINIOS ARCEOS process collected case={case} pid={pid} status=23 slots=0 blocked_observed={blocked}"
            );
            return;
        }
        axtask::yield_now();
    }
    panic!("orphan process did not exit: {case}");
}

pub fn check() {
    println!("MINIOS ARCEOS process-v1 begin");
    const SPECIFIC: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/process-specific.elf"));
    run("warmup", SPECIFIC);
    run(
        "capacity-warmup",
        include_bytes!(concat!(env!("OUT_DIR"), "/process-capacity.elf")),
    );
    let baseline = userspace::resources();
    println!(
        "MINIOS ARCEOS process baseline pages={} heap={}",
        baseline.0, baseline.1
    );
    for round in 1..=8 {
        println!("MINIOS ARCEOS process round={round} begin");
        for (case, image) in [
            ("specific", SPECIFIC),
            (
                "capacity",
                include_bytes!(concat!(env!("OUT_DIR"), "/process-capacity.elf")).as_slice(),
            ),
            (
                "any",
                include_bytes!(concat!(env!("OUT_DIR"), "/process-any.elf")).as_slice(),
            ),
            (
                "fault-child",
                include_bytes!(concat!(env!("OUT_DIR"), "/process-fault-child.elf")).as_slice(),
            ),
            (
                "preexited",
                include_bytes!(concat!(env!("OUT_DIR"), "/process-preexited.elf")).as_slice(),
            ),
            (
                "orphan",
                include_bytes!(concat!(env!("OUT_DIR"), "/process-orphan.elf")).as_slice(),
            ),
        ] {
            run(case, image);
            let after = userspace::resources();
            println!(
                "MINIOS ARCEOS process resources case={case} pages={} heap={}",
                after.0, after.1
            );
            assert_eq!(after, baseline);
        }
        println!("MINIOS ARCEOS process round={round} complete");
    }
    #[cfg(feature = "allocation-audit")]
    for (kind, count) in if cfg!(feature = "eager-fork") {
        [(1, 12), (2, 13)]
    } else {
        [(1, 4), (2, 5)]
    } {
        for nth in 1..=count {
            FAILURE.store(kind * 100 + nth, Ordering::Relaxed);
            println!("MINIOS ARCEOS process injection kind={kind} nth={nth} begin");
            run(
                "fork-failure",
                include_bytes!(concat!(env!("OUT_DIR"), "/process-fork-failure.elf")),
            );
            assert_eq!(FAILURE.load(Ordering::Relaxed), 0);
            let after = userspace::resources();
            assert_eq!(after, baseline);
            println!(
                "MINIOS ARCEOS process injection kind={kind} nth={nth} complete pages={} heap={}",
                after.0, after.1
            );
        }
    }
    println!("MINIOS ARCEOS process-v1 complete");
}

#[cfg(feature = "allocation-audit")]
static FAILURE: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

#[cfg(feature = "allocation-audit")]
fn audit_fork(pid: usize, frame: &TrapFrame) -> Option<isize> {
    let plan = FAILURE.swap(0, Ordering::Relaxed);
    if plan == 0 {
        return None;
    }
    fn owner() -> usize {
        axtask::current().id().as_u64() as usize
    }
    let (kind, nth) = (plan / 100, plan % 100);
    let _guard = kernel_guard::NoPreemptIrqSave::new();
    let snapshot = TABLE.lock().current(pid).live().space.snapshot();
    let before = userspace::resources();
    let slots = TABLE.lock().slots.iter().flatten().count();
    axalloc::failure::arm(kind, nth, owner);
    let result = fork(pid, frame);
    let (attempts, triggered) = axalloc::failure::finish();
    let after = userspace::resources();
    println!(
        "MINIOS ARCEOS process fork-failed parent={pid} kind={kind} nth={nth} attempts={attempts} triggered={triggered} result={result} slots={slots} before_pages={} after_pages={} before_heap={} after_heap={} parent=unchanged",
        before.0, after.0, before.1, after.1
    );
    assert_eq!(result, mini_abi::ENOMEM);
    assert!(triggered);
    assert_eq!(attempts, nth);
    assert_eq!(TABLE.lock().slots.iter().flatten().count(), slots);
    assert!(
        TABLE
            .lock()
            .current(pid)
            .live()
            .space
            .matches_snapshot(&snapshot)
    );
    assert_eq!(before, after);
    Some(result)
}
