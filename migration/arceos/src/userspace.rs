use crate::memory::UserMemory as AddrSpace;
use axcpu::trap::USER_EXCEPTION;
use axhal::{
    context::{TrapFrame, UspaceContext},
    paging::MappingFlags,
    trap::{PAGE_FAULT, PageFaultFlags, SYSCALL, register_trap_handler},
};
use axtask::{TaskExtRef, TaskInner};
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};
use learning_core::elf::ElfImage;
use memory_addr::VirtAddr;
use std::{println, sync::Arc};

const USER_LOW: usize = 0x1000;
pub(crate) const STACK_BOTTOM: usize = 0x7fc000;
pub(crate) const USER_END: usize = 0x800000;
const OK: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ok.elf"));
const NULL_READ: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/null-read.elf"));
const TEXT_WRITE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/text-write.elf"));
const STACK_EXECUTE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/stack-execute.elf"));
const KERNEL_READ: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/kernel-read.elf"));
const PREEMPT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/preempt.elf"));
const RUST: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/rust.elf"));
const ILLEGAL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/illegal.elf"));
const BREAK32: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/break32.elf"));
const BREAK16: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/break16.elf"));
const PRIVILEGED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/privileged.elf"));
const USER_GATE: usize = 0x13000;

struct UserTask {
    context: UspaceContext,
    pid: usize,
    completion: Arc<Completion>,
}

pub(crate) struct Completion {
    status: AtomicI32,
    calls: AtomicUsize,
    faults: AtomicUsize,
    fault_address: AtomicUsize,
    fault_access: AtomicUsize,
    exception: AtomicUsize,
    reaped: AtomicBool,
    wait: axtask::WaitQueue,
}
axtask::def_task_ext!(UserTask);

impl Completion {
    pub(crate) fn is_reaped(&self) -> bool {
        self.reaped.load(Ordering::Acquire)
    }

    pub(crate) fn status(&self) -> i32 {
        debug_assert!(self.is_reaped());
        self.status.load(Ordering::Relaxed)
    }

    pub(crate) fn wait(&self) -> i32 {
        self.wait.wait_until(|| self.is_reaped());
        self.status()
    }
}

impl UserTask {
    fn exit(&self, status: i32) -> ! {
        self.completion.status.store(status, Ordering::Relaxed);
        crate::process::exited(self.pid, status);
        axtask::exit(status)
    }
}

impl Drop for UserTask {
    fn drop(&mut self) {
        self.completion.reaped.store(true, Ordering::Release);
        self.completion.wait.notify_one(false);
        crate::process::reaped(self.pid);
    }
}

pub(crate) struct LoadedProgram {
    pub space: AddrSpace,
    pub entry: usize,
}

impl LoadedProgram {
    pub fn from_elf(image: &[u8]) -> Result<Self, isize> {
        let (space, entry) = load(image).map_err(|error| match error {
            axerrno::AxError::NoMemory => mini_abi::ENOMEM,
            _ => mini_abi::EINVAL,
        })?;
        Ok(Self { space, entry })
    }
}

fn load(image: &[u8]) -> Result<(AddrSpace, usize), axerrno::AxError> {
    let elf = ElfImage::parse(image, USER_LOW, STACK_BOTTOM - 4096)
        .map_err(|_| axerrno::AxError::InvalidInput)?;
    let pages = elf
        .segments()
        .map(|segment| {
            ((segment.virtual_addr + segment.memory_size + 4095) & !4095) / 4096
                - (segment.virtual_addr & !4095) / 4096
        })
        .sum::<usize>()
        + (USER_END - STACK_BOTTOM) / 4096;
    let mut space = AddrSpace::new(pages)?;
    for segment in elf.segments() {
        let start = segment.virtual_addr & !4095;
        let end = (segment.virtual_addr + segment.memory_size + 4095) & !4095;
        let mut flags = MappingFlags::USER | MappingFlags::READ;
        if segment.flags & 2 != 0 {
            flags |= MappingFlags::WRITE;
        }
        if segment.flags & 1 != 0 {
            flags |= MappingFlags::EXECUTE;
        }
        space.map_zero(start, end - start, flags)?;
        // Copy through the kernel's physical map, keeping final user permissions RX/R/RW.
        space.write(
            segment.virtual_addr.into(),
            &image[segment.file_offset..segment.file_offset + segment.file_size],
        )?;
        for address in (start..end).step_by(4096) {
            let (_, actual, _) = space
                .page_table()
                .query(address.into())
                .map_err(|_| axerrno::AxError::BadAddress)?;
            assert_eq!(actual, flags);
        }
    }
    space.init_heap(
        elf.segments()
            .map(|s| (s.virtual_addr + s.memory_size + 4095) & !4095)
            .max()
            .ok_or(axerrno::AxError::InvalidInput)?,
    )?;
    space.map_zero(
        STACK_BOTTOM,
        USER_END - STACK_BOTTOM,
        MappingFlags::USER | MappingFlags::READ | MappingFlags::WRITE,
    )?;
    assert!(
        space
            .page_table()
            .query((STACK_BOTTOM - 4096).into())
            .is_err()
    );
    Ok((space, elf.entry()))
}

fn enter_user() {
    let current = axtask::current();
    let user = current.task_ext();
    let kernel_stack = current.kernel_stack_top().unwrap();
    // enter_uspace writes GP/TP into the trap slot at the top of this stack.
    // Keep its source context in task-owned storage, never in that stack slot.
    unsafe { user.context.enter_uspace(kernel_stack) }
}

#[register_trap_handler(SYSCALL)]
fn syscall(frame: &TrapFrame, number: usize) -> isize {
    assert_eq!(
        frame.sstatus.bits() & ((1 << 8) | (1 << 18)),
        0,
        "SPP/SUM must be clear"
    );
    let current = axtask::current();
    let user = current.task_ext();
    let shutdown = cfg!(feature = "user-shell")
        && number == mini_abi::SHUTDOWN
        && crate::process::is_root(user.pid);
    if number == mini_abi::EXIT || shutdown {
        let status = if shutdown { 0 } else { frame.arg0() as i32 };
        if !crate::process::contains(user.pid) {
            println!("MINIOS ARCEOS user exit pid={} status={status}", user.pid);
        }
        user.exit(status);
    }
    if crate::process::contains(user.pid) {
        return crate::process::syscall(user.pid, frame, number);
    }
    user.completion.calls.fetch_add(1, Ordering::Relaxed);
    let result = match number {
        mini_abi::GETPID => user.pid as isize,
        _ => mini_abi::ENOSYS,
    };
    println!(
        "MINIOS ARCEOS user syscall pid={} nr={number} result={result}",
        user.pid
    );
    result
}

#[register_trap_handler(PAGE_FAULT)]
fn page_fault(address: VirtAddr, access: PageFaultFlags, from_user: bool) -> bool {
    if !from_user {
        return false;
    }
    let current = axtask::current();
    let user = current.task_ext();
    let status = match crate::process::cow_fault(user.pid, address.as_usize(), access) {
        Ok(true) => return true,
        Ok(false) => -11,
        Err(axerrno::AxError::NoMemory) => -12,
        Err(axerrno::AxError::Io | axerrno::AxError::UnexpectedEof) => -7,
        Err(_) => -11,
    };
    user.completion.faults.fetch_add(1, Ordering::Relaxed);
    user.completion
        .fault_address
        .store(address.as_usize(), Ordering::Relaxed);
    user.completion
        .fault_access
        .store(access.bits() as usize, Ordering::Relaxed);
    let access = if access.contains(PageFaultFlags::WRITE) {
        "write"
    } else if access.contains(PageFaultFlags::EXECUTE) {
        "execute"
    } else {
        "read"
    };
    println!(
        "MINIOS ARCEOS user fault pid={} access={access} address={:#x} status={status}",
        user.pid,
        address.as_usize()
    );
    user.exit(status);
}

fn preemption_worker(space: &AddrSpace) -> impl Fn() -> bool {
    let (physical, flags, _) = space.page_table().query(USER_GATE.into()).unwrap();
    assert!(flags.contains(MappingFlags::USER | MappingFlags::WRITE));
    let gate = axhal::mem::phys_to_virt(physical).as_usize();
    let _guard = kernel_guard::NoPreemptIrqSave::new();
    let worker = axtask::spawn_raw(
        move || {
            // The supervisor keeps the mapped page alive until both tasks are gone.
            // Aligned 64-bit user loads/stores and these atomic accesses share the gate.
            let request = unsafe { &*(gate as *const AtomicUsize) };
            let response = unsafe { &*((gate + 8) as *const AtomicUsize) };
            for _ in 0..10_000 {
                if request.load(Ordering::Acquire) == 1 {
                    response.store(2, Ordering::Release);
                    return;
                }
                axtask::yield_now();
            }
            panic!("user preemption handshake never started");
        },
        "user-observer".into(),
        16 * 1024,
    );
    let retired = Arc::downgrade(&worker);
    move || retired.strong_count() == 0
}

pub(crate) fn sync_user_instructions() {
    // This migration is single-hart: publish copied code to local instruction fetch.
    unsafe {
        core::arch::asm!("fence.i", options(nostack));
    }
}

pub(crate) fn prepare_task(
    space: &AddrSpace,
    entry: usize,
    argument: Option<usize>,
    resume: Option<&TrapFrame>,
) -> Result<(axtask::AxTaskRef, Arc<Completion>, usize), axerrno::AxError> {
    // A zero-sized closure avoids owning allocations on the non-returning user-entry path.
    let mut task = TaskInner::try_new(|| enter_user(), std::string::String::new(), 64 * 1024)
        .ok_or(axerrno::AxError::NoMemory)?;
    let pid = task.id().as_u64() as usize;
    task.ctx_mut().set_page_table_root(space.page_table_root());
    let mut frame = resume.copied().unwrap_or_default();
    if resume.is_none() {
        frame.sepc = entry;
        frame.regs.sp = USER_END;
        frame.regs.a0 = argument.unwrap_or(pid);
    }
    let (_, kernel_flags, _) = space
        .page_table()
        .query((enter_user as usize).into())
        .unwrap();
    assert!(kernel_flags.contains(MappingFlags::READ));
    assert!(!kernel_flags.contains(MappingFlags::USER));
    // SPP=User and SUM=0; kernel copies use checked physical mappings.
    frame.sstatus.set_spie(true);
    let completion = Arc::try_new(Completion {
        status: AtomicI32::new(i32::MIN),
        calls: AtomicUsize::new(0),
        faults: AtomicUsize::new(0),
        fault_address: AtomicUsize::new(0),
        fault_access: AtomicUsize::new(0),
        exception: AtomicUsize::new(0),
        reaped: AtomicBool::new(false),
        wait: axtask::WaitQueue::new(),
    })
    .map_err(|_| axerrno::AxError::NoMemory)?;
    task.init_task_ext(UserTask {
        context: UspaceContext::from(&frame),
        pid,
        completion: completion.clone(),
    })
    .ok_or(axerrno::AxError::NoMemory)?;
    let task = task.try_into_arc().ok_or(axerrno::AxError::NoMemory)?;
    sync_user_instructions();
    Ok((task, completion, pid))
}

fn run(
    case: &str,
    image: &[u8],
    expected_fault: Option<(usize, PageFaultFlags)>,
    argument: Option<usize>,
) {
    let exception = match case {
        "illegal" | "privileged" => Some((2, -4)),
        "break32" | "break16" => Some((3, -5)),
        _ => None,
    };
    let expected_status = exception
        .map(|(_, status)| status)
        .unwrap_or(if expected_fault.is_some() { -11 } else { 23 });
    let (space, entry) = load(image).expect("load validated user ELF");
    let worker = matches!(case, "warmup" | "preempt").then(|| preemption_worker(&space));
    let (task, completion, pid) =
        prepare_task(&space, entry, argument, None).expect("prepare user task");
    let argument = argument.unwrap_or(pid);
    println!("MINIOS ARCEOS user launch case={case} pid={pid} arg={argument:#x}");
    // Do not keep an external strong task reference across exit: upstream GC
    // sleeps after encountering a joiner-held task and is woken by the next exit.
    let retired = {
        let _guard = kernel_guard::NoPreemptIrqSave::new();
        let retired = Arc::downgrade(&task);
        axtask::spawn_prepared(task);
        retired
    };
    let status = completion.wait();
    // Keep the delayed-collector scheduling stimulus that exposed the old race.
    axtask::yield_now();
    let calls = completion.calls.load(Ordering::Relaxed);
    let faults = completion.faults.load(Ordering::Relaxed);
    assert_eq!(status, expected_status);
    assert_eq!((calls, faults), if status == 23 { (3, 0) } else { (0, 1) });
    if let Some((cause, _)) = exception {
        assert_eq!(completion.exception.load(Ordering::Relaxed), cause);
    }
    if let Some((address, access)) = expected_fault {
        assert_eq!(completion.fault_address.load(Ordering::Relaxed), address);
        assert_eq!(
            completion.fault_access.load(Ordering::Relaxed),
            (access | PageFaultFlags::USER).bits() as usize
        );
    }
    assert_eq!(
        axhal::asm::read_kernel_page_table(),
        axmm::kernel_page_table_root()
    );
    println!(
        "MINIOS ARCEOS user collected case={case} pid={pid} status={status} calls={calls} faults={faults}"
    );
    for _ in 0..10_000 {
        if retired.strong_count() == 0 && worker.as_ref().is_none_or(|finished| finished()) {
            if worker.is_some() {
                let mut gate = [0u8; 16];
                space.read(USER_GATE.into(), &mut gate).unwrap();
                assert_eq!(u64::from_le_bytes(gate[..8].try_into().unwrap()), 1);
                assert_eq!(u64::from_le_bytes(gate[8..].try_into().unwrap()), 2);
                println!("MINIOS ARCEOS user preemption pid={pid} request=1 response=2");
            }
            // All user and observer execution has ended before mapped pages are freed.
            drop(worker);
            drop(space);
            return;
        }
        axtask::yield_now();
    }
    panic!("user task GC did not complete: {case}");
}

pub(crate) fn resources() -> (usize, usize) {
    let allocator = axalloc::global_allocator();
    (allocator.used_pages(), allocator.used_bytes())
}

pub fn check() {
    assert_eq!(SYSCALL.len(), 1);
    assert_eq!(PAGE_FAULT.len(), 1);
    assert_eq!(USER_EXCEPTION.len(), 1);
    println!("MINIOS ARCEOS uspace-v1 begin");
    run("warmup", PREEMPT, None, None);
    let baseline = resources();
    println!(
        "MINIOS ARCEOS user baseline pages={} heap={}",
        baseline.0, baseline.1
    );
    assert!(matches!(
        load(&OK[..32]),
        Err(axerrno::AxError::InvalidInput)
    ));
    assert_eq!(resources(), baseline);
    println!(
        "MINIOS ARCEOS user rejected case=truncated error=InvalidInput pages={} heap={}",
        baseline.0, baseline.1
    );
    let mut invalid_entry = OK.to_vec();
    invalid_entry[24..32].copy_from_slice(&0x12000_u64.to_le_bytes());
    let before = resources();
    assert!(matches!(
        load(&invalid_entry),
        Err(axerrno::AxError::InvalidInput)
    ));
    assert_eq!(resources(), before);
    drop(invalid_entry);
    assert_eq!(resources(), baseline);
    println!(
        "MINIOS ARCEOS user rejected case=entry-data error=InvalidInput pages={} heap={}",
        baseline.0, baseline.1
    );
    let kernel_address = enter_user as usize;
    for round in 1..=8 {
        println!("MINIOS ARCEOS user round={round} begin");
        for (case, image, fault, argument) in [
            ("ok", OK, None, None),
            (
                "null-read",
                NULL_READ,
                Some((0, PageFaultFlags::READ)),
                None,
            ),
            (
                "text-write",
                TEXT_WRITE,
                Some((0x10000, PageFaultFlags::WRITE)),
                None,
            ),
            (
                "stack-execute",
                STACK_EXECUTE,
                Some((USER_END - 16, PageFaultFlags::EXECUTE)),
                None,
            ),
            (
                "kernel-read",
                KERNEL_READ,
                Some((kernel_address, PageFaultFlags::READ)),
                Some(kernel_address),
            ),
            ("preempt", PREEMPT, None, None),
            ("rust", RUST, None, None),
            ("illegal", ILLEGAL, None, None),
            ("break32", BREAK32, None, None),
            ("break16", BREAK16, None, None),
            ("privileged", PRIVILEGED, None, None),
            ("ok-after", OK, None, None),
        ] {
            run(case, image, fault, argument);
            let after = resources();
            println!(
                "MINIOS ARCEOS user resources case={case} pages={} heap={}",
                after.0, after.1
            );
            assert_eq!(after, baseline, "user task resources not restored: {case}");
        }
        println!("MINIOS ARCEOS user round={round} complete");
    }
    println!("MINIOS ARCEOS uspace-v1 complete");
}

#[register_trap_handler(USER_EXCEPTION)]
fn user_exception(frame: &TrapFrame, cause: usize, value: usize) -> bool {
    assert_eq!(frame.sstatus.bits() & (1 << 8), 0);
    let current = axtask::current();
    let user = current.task_ext();
    // Original MiniOS programs observe -11 through waitpid for synchronous user
    // exceptions. Standalone ArceOS teaching probes distinguish SIGILL and SIGTRAP.
    let status = match (cfg!(feature = "user-shell"), cause) {
        (false, 2) => -4,
        (false, 3) => -5,
        _ => -11,
    };
    user.completion.exception.store(cause, Ordering::Relaxed);
    user.completion.faults.fetch_add(1, Ordering::Relaxed);
    println!(
        "MINIOS ARCEOS user trap pid={} cause={cause} pc={:#x} value={value:#x} status={status}",
        user.pid, frame.sepc
    );
    user.exit(status);
}

#[cfg(feature = "allocation-audit")]
pub fn allocation_check() {
    use axalloc::failure;
    fn owner() -> usize {
        axtask::current().id().as_u64() as usize
    }
    println!("MINIOS ARCEOS allocation-v1 begin");
    let baseline = resources();
    let (control, _) = load(OK).unwrap();
    let stable = resources();
    fn prepare() -> Result<(AddrSpace, axtask::AxTaskRef, Arc<Completion>), axerrno::AxError> {
        let (space, entry) = load(OK)?;
        let (task, completion, _) = prepare_task(&space, entry, None, None)?;
        Ok((space, task, completion))
    }
    for (kind, name, expected) in [(1, "page", 12), (2, "byte", 13)] {
        let guard = kernel_guard::NoPreemptIrqSave::new();
        failure::arm(kind, usize::MAX, owner);
        let good = prepare().unwrap();
        let (count, fired) = failure::finish();
        drop(good);
        drop(guard);
        assert!(!fired);
        assert_eq!(count, expected);
        assert_eq!(resources(), stable);
        println!(
            "MINIOS ARCEOS allocation baseline kind={name} attempts={count} pages={} heap={}",
            stable.0, stable.1
        );
        for nth in 1..=count {
            let guard = kernel_guard::NoPreemptIrqSave::new();
            failure::arm(kind, nth, owner);
            let result = prepare();
            let (attempts, triggered) = failure::finish();
            let error = result.err();
            drop(guard);
            let after = resources();
            let mut data = [0; 8];
            control.read(0x12000.into(), &mut data).unwrap();
            assert_eq!(u64::from_le_bytes(data), 73);
            println!(
                "MINIOS ARCEOS allocation failure kind={name} nth={nth} attempts={attempts} triggered={triggered} error={error:?} pages={} heap={} control=73",
                after.0, after.1
            );
            assert!(triggered);
            assert_eq!(attempts, nth);
            assert_eq!(error, Some(axerrno::AxError::NoMemory));
            assert_eq!(after, stable);
            let (retry, task, completion) = prepare().unwrap();
            retry.read(0x12000.into(), &mut data).unwrap();
            assert_eq!(u64::from_le_bytes(data), 73);
            drop((task, completion, retry));
            assert_eq!(resources(), stable);
            println!(
                "MINIOS ARCEOS allocation retry kind={name} nth={nth} value=73 pages={} heap={}",
                resources().0,
                resources().1
            );
        }
    }
    drop(control);
    assert_eq!(resources(), baseline);
    backend_check();
    cancellation_check();
    assert_eq!(resources(), baseline);
    println!(
        "MINIOS ARCEOS allocation-v1 complete pages={} heap={}",
        baseline.0, baseline.1
    );
}

#[cfg(feature = "allocation-audit")]
fn backend_check() {
    fn owner() -> usize {
        axtask::current().id().as_u64() as usize
    }
    fn prepare() -> Result<axmm::AddrSpace, axerrno::AxError> {
        let mut space = axmm::new_user_aspace(USER_LOW.into(), USER_END - USER_LOW)?;
        space.map_alloc(
            0x1ff000.into(),
            3 * 4096,
            MappingFlags::USER | MappingFlags::READ | MappingFlags::WRITE,
            true,
        )?;
        Ok(space)
    }
    let baseline = resources();
    for nth in 1..=7 {
        let guard = kernel_guard::NoPreemptIrqSave::new();
        axalloc::failure::arm(1, nth, owner);
        let result = prepare();
        let (attempts, triggered) = axalloc::failure::finish();
        assert!(matches!(result, Err(axerrno::AxError::NoMemory)));
        drop(result);
        drop(guard);
        assert!(triggered);
        assert_eq!(attempts, nth);
        assert_eq!(resources(), baseline);
        let retry = prepare().unwrap();
        retry.write(0x1ffffd.into(), b"abcdef").unwrap();
        let mut bytes = [0; 6];
        retry.read(0x1ffffd.into(), &mut bytes).unwrap();
        assert_eq!(&bytes, b"abcdef");
        drop(retry);
        assert_eq!(resources(), baseline);
        println!(
            "MINIOS ARCEOS allocation backend nth={nth} attempts={attempts} triggered=true error=NoMemory retry=abcdef pages={} heap={}",
            baseline.0, baseline.1
        );
    }
}

#[cfg(feature = "allocation-audit")]
fn cancellation_check() {
    use axalloc::failure;
    static DROPS: AtomicUsize = AtomicUsize::new(0);
    struct Owned;
    impl Drop for Owned {
        fn drop(&mut self) {
            DROPS.fetch_add(1, Ordering::Relaxed);
        }
    }
    fn owner() -> usize {
        axtask::current().id().as_u64() as usize
    }
    for (case, nth) in [("cancel", usize::MAX), ("entry-oom", 2), ("wrapper-oom", 3)] {
        let before = resources();
        DROPS.store(0, Ordering::Relaxed);
        // Non-zero captured storage exercises ownership before first dispatch.
        let captured = (Owned, [73u8; 16]);
        let guard = kernel_guard::NoPreemptIrqSave::new();
        failure::arm(2, nth, owner);
        let result = TaskInner::try_new(
            move || drop(captured),
            std::string::String::new(),
            64 * 1024,
        )
        .and_then(TaskInner::try_into_arc);
        let (attempts, triggered) = failure::finish();
        assert_eq!(result.is_some(), case == "cancel");
        drop(result);
        drop(guard);
        assert_eq!(DROPS.load(Ordering::Relaxed), 1);
        assert_eq!(resources(), before);
        println!(
            "MINIOS ARCEOS allocation capture case={case} attempts={attempts} triggered={triggered} drops=1 pages={} heap={}",
            before.0, before.1
        );
    }
}
