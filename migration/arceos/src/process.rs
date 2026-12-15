//! Bounded single-threaded processes on ArceOS tasks, with transactional COW fork.
use crate::{
    memory::UserMemory,
    userspace::{self, Completion},
};
use axhal::{context::TrapFrame, paging::MappingFlags, time::monotonic_time_nanos as now};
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

struct Process {
    name: [u8; 32],
    pid: usize,
    parent: usize,
    state: usize,
    child_deadline: Option<u64>,
    status: i32,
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
    fn live(&self) -> &Resources {
        self.resources.as_ref().expect("running process")
    }

    fn live_mut(&mut self) -> &mut Resources {
        self.resources.as_mut().expect("running process")
    }
}
static TABLE: SpinNoIrq<[Option<Process>; CAPACITY]> = SpinNoIrq::new([const { None }; CAPACITY]);
static EVENTS: axtask::WaitQueue = axtask::WaitQueue::new();

pub(crate) fn with_memory<T>(
    pid: usize,
    action: impl FnOnce(&mut UserMemory) -> Result<T, isize>,
) -> Result<T, isize> {
    let mut table = TABLE.lock();
    let process = table
        .iter_mut()
        .flatten()
        .find(|p| p.pid == pid)
        .ok_or(mini_abi::ENOSYS)?;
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
    let process = table.iter_mut().flatten().find(|p| p.pid == pid).unwrap();
    #[cfg(feature = "disk-shell")]
    {
        let result = process.live().space.flush_mappings();
        mapping::rearm(&mut *table);
        result?;
    }
    #[cfg(feature = "disk-shell")]
    let process = table.iter_mut().flatten().find(|p| p.pid == pid).unwrap();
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
    let root = table
        .iter()
        .flatten()
        .find(|p| p.pid == pid)
        .unwrap()
        .live()
        .space
        .page_table_root();
    (root, table.iter().flatten().count())
}

pub fn is_root(pid: usize) -> bool {
    TABLE
        .lock()
        .iter()
        .flatten()
        .any(|p| p.pid == pid && p.parent == 0)
}

pub fn contains(pid: usize) -> bool {
    TABLE.lock().iter().flatten().any(|p| p.pid == pid)
}

pub fn exited(pid: usize, status: i32) {
    let _guard = kernel_guard::NoPreemptIrqSave::new();
    let mut released = None;
    let mut table = TABLE.lock();
    if let Some(p) = table.iter_mut().flatten().find(|p| p.pid == pid) {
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
        p.state = mini_abi::TASK_ZOMBIE;
        p.status = status;
        println!("MINIOS ARCEOS process exit pid={pid} status={status}");
        for child in table.iter_mut().flatten().filter(|p| p.parent == pid) {
            child.parent = usize::MAX;
        }
    }
    #[cfg(feature = "disk-shell")]
    mapping::rearm(&mut *table);
    drop(table);
    fd::release(released);
    word::after_detach();
    collect_orphans();
    EVENTS.notify_all(false);
}

fn collect_orphans() {
    loop {
        let retired = {
            let mut table = TABLE.lock();
            table
                .iter_mut()
                .find(|p| {
                    p.as_ref().is_some_and(|p| {
                        p.parent == usize::MAX && p.completion.reaped.load(Ordering::Acquire)
                    })
                })
                .and_then(Option::take)
        };
        let Some(p) = retired else {
            break;
        };
        println!(
            "MINIOS ARCEOS process orphan-reaped pid={} status={}",
            p.pid, p.status
        );
        drop(p);
    }
}

pub fn reaped() {
    collect_orphans();
    EVENTS.notify_all(false);
}

fn fork(pid: usize, frame: &TrapFrame) -> isize {
    let _guard = kernel_guard::NoPreemptIrqSave::new();
    let table = TABLE.lock();
    let Some(slot) = table.iter().position(Option::is_none) else {
        println!("MINIOS ARCEOS process fork-rejected parent={pid} error=-11 slots=8");
        return mini_abi::EAGAIN;
    };
    let parent = table.iter().flatten().find(|p| p.pid == pid).unwrap();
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
        table
            .iter_mut()
            .flatten()
            .find(|p| p.pid == pid)
            .unwrap()
            .live_mut()
            .space
            .commit_cow();
    }
    space.committed_fork(cfg!(feature = "eager-fork"));
    table[slot] = Some(Process {
        name,
        pid: child,
        parent: pid,
        state: mini_abi::TASK_RUNNING,
        child_deadline: None,
        status: 0,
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
    let set_state = |state| {
        TABLE
            .lock()
            .iter_mut()
            .flatten()
            .find(|p| p.pid == pid)
            .unwrap()
            .state = state;
    };
    set_state(mini_abi::TASK_WAITING);
    queue.wait_until(ready);
    set_state(mini_abi::TASK_RUNNING);
}

fn child_ready(parent: usize, requested: usize) -> bool {
    let table = TABLE.lock();
    table
        .iter()
        .flatten()
        .filter(|p| p.parent == parent && (requested == usize::MAX || p.pid == requested))
        .any(|p| p.completion.reaped.load(Ordering::Acquire))
}

enum Wait {
    Poll,
    Block,
    Until(u64),
}

fn wait(pid: usize, requested: usize, status: usize, mode: Wait) -> isize {
    let mut table = TABLE.lock();
    loop {
        let matches =
            |p: &Process| p.parent == pid && (requested == usize::MAX || p.pid == requested);
        if !table.iter().flatten().any(matches) {
            return mini_abi::ECHILD;
        }
        let parent = table.iter().flatten().find(|p| p.pid == pid).unwrap();
        if !parent
            .live()
            .space
            .can_access(status, 4, MappingFlags::USER | MappingFlags::WRITE)
        {
            println!(
                "MINIOS ARCEOS process wait-rejected parent={pid} target={requested} error=-14"
            );
            return mini_abi::EFAULT;
        }
        let ready = table.iter().position(|p| {
            p.as_ref()
                .is_some_and(|p| matches(p) && p.completion.reaped.load(Ordering::Acquire))
        });
        if let Some(slot) = ready {
            let status_value = table[slot].as_ref().unwrap().status;
            let child_pid = table[slot].as_ref().unwrap().pid;
            let parent = table.iter_mut().flatten().find(|p| p.pid == pid).unwrap();
            let space = &mut parent.live_mut().space;
            let bytes = status_value.to_le_bytes();
            #[cfg(feature = "allocation-audit")]
            let injected = crate::heap_audit::wait(space, pid, status, &bytes)
                .or_else(|| crate::cow::audit_write(space, status, Some(&bytes)));
            #[cfg(not(feature = "allocation-audit"))]
            let injected: Option<axerrno::AxResult<()>> = None;
            if let Err(error) = injected.unwrap_or_else(|| space.write_user(status.into(), &bytes))
            {
                let error = memory_error(error);
                println!(
                    "MINIOS ARCEOS process wait-failed parent={pid} child={child_pid} error={error} zombie=preserved"
                );
                return error;
            }
            let child = table[slot].take().unwrap();
            drop(table);
            let result = child.pid;
            println!(
                "MINIOS ARCEOS process waited parent={pid} child={} status={}",
                child.pid, child.status
            );
            drop(child);
            return result as isize;
        }
        // A completed child wins at the locked check, including for a
        // deadline of zero. Expiry never writes status or removes a child.
        let deadline = match mode {
            Wait::Poll => return mini_abi::EAGAIN,
            Wait::Block => None,
            Wait::Until(at) if now() >= at => return mini_abi::ETIMEDOUT,
            Wait::Until(at) => Some(at),
        };
        let parent = table.iter_mut().flatten().find(|p| p.pid == pid).unwrap();
        parent.child_deadline = deadline;
        parent.state = mini_abi::TASK_WAITING;
        println!("MINIOS ARCEOS process parked parent={pid} target={requested}");
        drop(table);
        // Recheck the clock under the queue lock too. A tick between
        // dropping TABLE and joining EVENTS must not be lost.
        EVENTS.wait_until(|| child_ready(pid, requested) || deadline.is_some_and(|at| now() >= at));
        table = TABLE.lock();
        let parent = table.iter_mut().flatten().find(|p| p.pid == pid).unwrap();
        parent.child_deadline = None;
        parent.state = mini_abi::TASK_RUNNING;
    }
}

fn taskinfo(pid: usize, start: usize, buffer: usize, capacity: usize) -> isize {
    if capacity > CAPACITY {
        return mini_abi::EINVAL;
    }
    let mut table = TABLE.lock();
    let parent = table.iter().flatten().find(|p| p.pid == pid).unwrap();
    if !parent.live().space.can_access(
        buffer,
        capacity * 56,
        MappingFlags::USER | MappingFlags::WRITE,
    ) {
        return mini_abi::EFAULT;
    }
    let mut bytes = [0u8; CAPACITY * 56];
    let mut count = 0;
    for p in table.iter_mut().skip(start).flatten().take(capacity) {
        let state = if p.state == mini_abi::TASK_ZOMBIE {
            mini_abi::TASK_ZOMBIE
        } else if p.state == mini_abi::TASK_WAITING
            && p.task.upgrade().is_some_and(|task| task.is_blocked())
        {
            p.blocked_observed = true;
            mini_abi::TASK_WAITING
        } else if p.pid == pid {
            mini_abi::TASK_RUNNING
        } else {
            // This port has a single hart; only the syscall caller is running.
            mini_abi::TASK_READY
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
    let parent = table.iter_mut().flatten().find(|p| p.pid == pid).unwrap();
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
    let Some(process) = table.iter_mut().flatten().find(|p| p.pid == pid) else {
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
    match number {
        #[cfg(feature = "user-shell")]
        mini_abi::READ_WAIT => fd::io(pid, number, frame.regs.a0, frame.regs.a1, frame.regs.a2),
        mini_abi::WRITE | mini_abi::READ => {
            fd::io(pid, number, frame.regs.a0, frame.regs.a1, frame.regs.a2)
        }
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
        | mini_abi::STATFS => {
            filesystem::dispatch(pid, number, [frame.regs.a0, frame.regs.a1, frame.regs.a2])
                .unwrap_or_else(|e| e)
        }
        #[cfg(feature = "disk-io-audit")]
        1101 if [frame.regs.a0, frame.regs.a1, frame.regs.a2] == [2, 0, 0] => crate::pipe::active(),
        mini_abi::WAIT_WORD | mini_abi::WAKE_WORD if frame.regs.a2 != 0 => mini_abi::EINVAL,
        mini_abi::MONOTONIC_NS => {
            if [frame.regs.a0, frame.regs.a1, frame.regs.a2] != [0; 3] {
                return mini_abi::EINVAL;
            }
            isize::try_from(now()).unwrap_or(mini_abi::ERANGE)
        }
        mini_abi::WAIT_WORD | mini_abi::WAIT_WORD_UNTIL => {
            let until = (number == mini_abi::WAIT_WORD_UNTIL).then_some(frame.regs.a2);
            word::wait(pid, frame.regs.a0, frame.regs.a1, until).unwrap_or_else(|e| e)
        }
        mini_abi::WAKE_WORD => word::wake(pid, frame.regs.a0, frame.regs.a1).unwrap_or_else(|e| e),
        mini_abi::PIPE => fd::pipe(pid, frame.regs.a0),
        mini_abi::CLOSE => fd::close(pid, frame.regs.a0),
        mini_abi::DUP2 => fd::dup2(pid, frame.regs.a0, frame.regs.a1),
        mini_abi::MMAP
        | mini_abi::MSYNC
        | mini_abi::MUNMAP
        | mini_abi::MINCORE
        | mini_abi::MPROTECT
        | mini_abi::MADVISE => mapping::dispatch(pid, frame, number).unwrap_or_else(|errno| errno),
        mini_abi::BRK => TABLE
            .lock()
            .iter_mut()
            .flatten()
            .find(|p| p.pid == pid)
            .unwrap()
            .live_mut()
            .space
            .brk(frame.regs.a0),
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
                _ if frame.regs.a2 <= isize::MAX as usize => Wait::Until(frame.regs.a2 as u64),
                _ => return mini_abi::EINVAL,
            };
            wait(pid, frame.regs.a0, frame.regs.a1, mode)
        }
        mini_abi::VMSTAT => {
            if frame.regs.a1 != core::mem::size_of::<mini_abi::VmInfo>() || frame.regs.a2 != 1 {
                return mini_abi::EINVAL;
            }
            let mut table = TABLE.lock();
            let p = table
                .iter_mut()
                .flatten()
                .find(|p| p.pid == pid)
                .unwrap()
                .live_mut();
            #[cfg(feature = "allocation-audit")]
            if let Some(result) = crate::heap_audit::vmstat(&mut p.space, pid, frame.regs.a0) {
                return result.map_or_else(memory_error, |_| 0);
            }
            p.space
                .copy_vm_info(frame.regs.a0)
                .map_or_else(memory_error, |_| 0)
        }
        mini_abi::MEMINFO => with_memory(pid, |space| {
            let allocator = axalloc::global_allocator();
            space
                .prepare_write(frame.regs.a0, 32)
                .map_err(memory_error)?;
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
            space
                .write_user(frame.regs.a0.into(), &bytes)
                .map_err(memory_error)?;
            Ok(0)
        })
        .unwrap_or_else(|e| e),
        mini_abi::TASKINFO => taskinfo(pid, frame.regs.a0, frame.regs.a1, frame.regs.a2),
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
        assert!(table.iter().all(Option::is_none));
        table[0] = Some(Process {
            name: program_name(case),
            pid,
            parent: 0,
            state: mini_abi::TASK_RUNNING,
            child_deadline: None,
            status: 0,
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
    completion
        .wait
        .wait_until(|| completion.reaped.load(Ordering::Acquire));
    let root = TABLE.lock()[0].take().unwrap();
    assert_eq!(root.pid, pid);
    Ok((
        pid,
        completion.status.load(Ordering::Relaxed),
        root.blocked_observed,
    ))
}

pub(crate) fn run_with_argument(case: &str, image: &[u8], argument: Option<usize>) {
    let program = userspace::LoadedProgram::from_elf(image).expect("load test program");
    let (pid, status, blocked) = supervise(case, program, argument).expect("start test task");
    assert_eq!(status, 23, "process program {case}");
    assert_eq!(blocked, !matches!(case, "preexited" | "orphan"));
    for _ in 0..10000 {
        if TABLE.lock().iter().all(Option::is_none) {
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
    let snapshot = TABLE
        .lock()
        .iter()
        .flatten()
        .find(|p| p.pid == pid)
        .unwrap()
        .live()
        .space
        .snapshot();
    let before = userspace::resources();
    let slots = TABLE.lock().iter().flatten().count();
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
    assert_eq!(TABLE.lock().iter().flatten().count(), slots);
    assert!(
        TABLE
            .lock()
            .iter()
            .flatten()
            .find(|p| p.pid == pid)
            .unwrap()
            .live()
            .space
            .matches_snapshot(&snapshot)
    );
    assert_eq!(before, after);
    Some(result)
}
