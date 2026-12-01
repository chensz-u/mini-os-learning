//! Prepare executable images before committing a process replacement.
use crate::{memory::UserMemory, process, process::run, userspace};
use axhal::context::TrapFrame;
#[cfg(feature = "allocation-audit")]
use core::sync::atomic::Ordering;
use std::println;

pub(crate) struct PreparedProgram {
    pub space: UserMemory,
    pub frame: TrapFrame,
    pub name: [u8; 32],
}

fn exec_prepare(pid: usize, pointer: usize, length: usize) -> Result<PreparedProgram, isize> {
    if length > 255 {
        return Err(mini_abi::EINVAL);
    }
    let mut bytes = [0u8; 255];
    process::read_user(pid, pointer, &mut bytes[..length])?;
    let text = core::str::from_utf8(&bytes[..length]).map_err(|_| mini_abi::EINVAL)?;
    let parsed = learning_core::command::Command::parse(text).map_err(|_| mini_abi::EINVAL)?;
    exec_image(pid, &parsed.args()[..parsed.len()])
}

fn execv_prepare(pid: usize, pointer: usize, count: usize) -> Result<PreparedProgram, isize> {
    if count == 0 || count > 16 {
        return Err(mini_abi::EINVAL);
    }
    let mut storage = [[0u8; 255]; 16];
    let mut lengths = [0usize; 16];
    {
        let read = |address: usize, bytes: &mut [u8]| process::read_user(pid, address, bytes);
        let mut pointers = [0u8; 128];
        read(pointer, &mut pointers[..count * 8])?;
        for index in 0..count {
            let address =
                usize::from_le_bytes(pointers[index * 8..index * 8 + 8].try_into().unwrap());
            for length in 0..=255 {
                let mut byte = [0u8];
                read(
                    address.checked_add(length).ok_or(mini_abi::EFAULT)?,
                    &mut byte,
                )?;
                if byte[0] == 0 {
                    lengths[index] = length;
                    break;
                }
                if length == 255 {
                    return Err(if index == 0 {
                        mini_abi::ENAMETOOLONG
                    } else {
                        mini_abi::EINVAL
                    });
                }
                storage[index][length] = byte[0];
            }
        }
    }
    let mut args = [""; 16];
    for index in 0..count {
        args[index] = core::str::from_utf8(&storage[index][..lengths[index]])
            .map_err(|_| mini_abi::EINVAL)?;
    }
    exec_image(pid, &args[..count])
}

fn exec_image(_pid: usize, args: &[&str]) -> Result<PreparedProgram, isize> {
    if args.is_empty() || args[0].is_empty() {
        return Err(mini_abi::EINVAL);
    }
    #[cfg(feature = "disk-shell")]
    let program = process::read_program(_pid, args[0])?;
    #[cfg(feature = "disk-shell")]
    let image = program.as_slice();
    #[cfg(all(feature = "user-shell", not(feature = "disk-shell")))]
    let image = crate::catalog::lookup(args[0]).ok_or(mini_abi::ENOENT)?;
    #[cfg(not(feature = "user-shell"))]
    let image: &[u8] = match args[0] {
        "exec-target" => include_bytes!(concat!(env!("OUT_DIR"), "/exec-target.elf")),
        "exec-chain" => include_bytes!(concat!(env!("OUT_DIR"), "/exec-chain.elf")),
        "exec-fault" => include_bytes!(concat!(env!("OUT_DIR"), "/exec-fault.elf")),
        _ => return Err(mini_abi::ENOENT),
    };
    let (space, entry) = userspace::load(image).map_err(|e| match e {
        axerrno::AxError::NoMemory => mini_abi::ENOMEM,
        _ => mini_abi::EINVAL,
    })?;
    let mut sp = 0x800000usize;
    let mut pointers = [0usize; 16];
    for (index, arg) in args.iter().enumerate().rev() {
        sp -= arg.len() + 1;
        space
            .write(sp.into(), arg.as_bytes())
            .map_err(|_| mini_abi::EFAULT)?;
        space
            .write((sp + arg.len()).into(), &[0])
            .map_err(|_| mini_abi::EFAULT)?;
        pointers[index] = sp;
    }
    sp = (sp - (args.len() + 1) * 8) & !15;
    for (index, pointer) in pointers[..args.len()].iter().enumerate() {
        space
            .write((sp + index * 8).into(), &pointer.to_le_bytes())
            .map_err(|_| mini_abi::EFAULT)?;
    }
    space
        .write((sp + args.len() * 8).into(), &0usize.to_le_bytes())
        .map_err(|_| mini_abi::EFAULT)?;
    let mut next = TrapFrame::default();
    next.sepc = entry;
    next.regs.sp = sp;
    next.regs.a0 = args.len();
    next.regs.a1 = sp;
    next.sstatus.set_spie(true);
    Ok(PreparedProgram {
        space,
        frame: next,
        name: process::program_name(args[0]),
    })
}

fn exec(pid: usize, frame: &mut TrapFrame, number: usize) -> Result<(), isize> {
    #[cfg(feature = "allocation-audit")]
    if let Some(error) = audit_exec(pid, frame, number) {
        return Err(error);
    }
    let prepared = if number == mini_abi::EXECV {
        execv_prepare(pid, frame.regs.a0, frame.regs.a1)?
    } else {
        exec_prepare(pid, frame.regs.a0, frame.regs.a1)?
    };
    let (old_root, new_root) = process::commit_image(pid, prepared, frame);
    println!(
        "MINIOS ARCEOS exec committed pid={pid} api={number} old_root={:#x} new_root={:#x} argc={} entry={:#x} sp={:#x}",
        old_root, new_root, frame.regs.a0, frame.sepc, frame.regs.sp
    );
    Ok(())
}

#[axcpu::trap::register_trap_handler(axcpu::trap::SYSCALL_FRAME)]
fn syscall_frame(frame: &mut TrapFrame, number: usize) -> bool {
    if !matches!(number, mini_abi::EXEC | mini_abi::EXECV) {
        return false;
    }
    assert_eq!(frame.sstatus.bits() & ((1 << 8) | (1 << 18)), 0);
    let pid = axtask::current().id().as_u64() as usize;
    if let Err(error) = exec(pid, frame, number) {
        println!("MINIOS ARCEOS exec rejected pid={pid} error={error}");
        frame.regs.a0 = error as usize;
        frame.sepc += 4;
    }
    true
}

pub fn check() {
    println!("MINIOS ARCEOS exec-v1 begin");
    const COMMAND: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/exec-command.elf"));
    const INVALID: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/exec-invalid.elf"));
    run("exec-warmup", COMMAND);
    let baseline = userspace::resources();
    println!(
        "MINIOS ARCEOS exec baseline pages={} heap={}",
        baseline.0, baseline.1
    );
    for round in 1..=8 {
        println!("MINIOS ARCEOS exec round={round} begin");
        for (case, image) in [("exec-command", COMMAND), ("exec-invalid", INVALID)] {
            run(case, image);
            let after = userspace::resources();
            assert_eq!(after, baseline, "exec resource recovery: {case}");
            println!(
                "MINIOS ARCEOS exec resources case={case} pages={} heap={}",
                after.0, after.1
            );
        }
        run(
            "exec-vector",
            include_bytes!(concat!(env!("OUT_DIR"), "/exec-vector.elf")),
        );
        let after = userspace::resources();
        assert_eq!(after, baseline);
        println!(
            "MINIOS ARCEOS exec resources case=exec-vector pages={} heap={}",
            after.0, after.1
        );
        for (case, image) in [
            (
                "exec-vector-max",
                include_bytes!(concat!(env!("OUT_DIR"), "/exec-vector-max.elf")).as_slice(),
            ),
            (
                "exec-chain",
                include_bytes!(concat!(env!("OUT_DIR"), "/exec-chain-driver.elf")).as_slice(),
            ),
            (
                "exec-fault",
                include_bytes!(concat!(env!("OUT_DIR"), "/exec-fault-driver.elf")).as_slice(),
            ),
        ] {
            run(case, image);
            let after = userspace::resources();
            assert_eq!(after, baseline);
            println!(
                "MINIOS ARCEOS exec resources case={case} pages={} heap={}",
                after.0, after.1
            );
        }
        println!("MINIOS ARCEOS exec round={round} complete");
    }
    #[cfg(feature = "allocation-audit")]
    exec_allocation_check(baseline);
    println!("MINIOS ARCEOS exec-v1 complete");
}

#[cfg(feature = "allocation-audit")]
static EXEC_FAILURE: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

#[cfg(feature = "allocation-audit")]
fn allocation_owner() -> usize {
    axtask::current().id().as_u64() as usize
}

#[cfg(feature = "allocation-audit")]
fn exec_allocation_check(baseline: (usize, usize)) {
    for kind in [1, 2] {
        let count = {
            let _guard = kernel_guard::NoPreemptIrqSave::new();
            let before = userspace::resources();
            let command =
                learning_core::command::Command::parse("exec-target 'two words' ''").unwrap();
            axalloc::failure::arm(kind, usize::MAX, allocation_owner);
            let prepared =
                exec_image(allocation_owner(), &command.args()[..command.len()]).unwrap();
            let (count, triggered) = axalloc::failure::finish();
            drop(prepared);
            let after = userspace::resources();
            assert!(!triggered && count > 0 && count < 64);
            assert_eq!(before, after);
            println!(
                "MINIOS ARCEOS exec profile kind={kind} attempts={count} triggered=false pages={} heap={}",
                after.0, after.1
            );
            count
        };
        for nth in 1..=count {
            println!("MINIOS ARCEOS exec injection kind={kind} nth={nth} begin");
            EXEC_FAILURE.store(kind * 100 + nth, Ordering::Relaxed);
            run(
                "exec-oom",
                include_bytes!(concat!(env!("OUT_DIR"), "/exec-oom.elf")),
            );
            assert_eq!(EXEC_FAILURE.load(Ordering::Relaxed), 0);
            let after = userspace::resources();
            assert_eq!(after, baseline);
            println!(
                "MINIOS ARCEOS exec injection kind={kind} nth={nth} complete pages={} heap={}",
                after.0, after.1
            );
        }
    }
    // Both pointer-vector copying and command parsing converge on the same
    // image transaction. Exercise the vector adapter at both ends of it.
    for (kind, nth) in [(1, 1), (1, 12), (2, 1)] {
        println!("MINIOS ARCEOS exec vector-injection kind={kind} nth={nth} begin");
        EXEC_FAILURE.store(kind * 100 + nth, Ordering::Relaxed);
        run(
            "exec-vector-oom",
            include_bytes!(concat!(env!("OUT_DIR"), "/exec-vector-oom.elf")),
        );
        assert_eq!(EXEC_FAILURE.load(Ordering::Relaxed), 0);
        let after = userspace::resources();
        assert_eq!(after, baseline);
        println!(
            "MINIOS ARCEOS exec vector-injection kind={kind} nth={nth} complete pages={} heap={}",
            after.0, after.1
        );
    }
}

#[cfg(feature = "allocation-audit")]
fn audit_exec(pid: usize, frame: &TrapFrame, number: usize) -> Option<isize> {
    let plan = EXEC_FAILURE.swap(0, Ordering::Relaxed);
    if plan == 0 {
        return None;
    }
    let (kind, nth) = (plan / 100, plan % 100);
    let _guard = kernel_guard::NoPreemptIrqSave::new();
    let before = userspace::resources();
    let root = axhal::asm::read_user_page_table();
    let slots = process::memory_state(pid).1;
    axalloc::failure::arm(kind, nth, allocation_owner);
    let result = if number == mini_abi::EXECV {
        execv_prepare(pid, frame.regs.a0, frame.regs.a1)
    } else {
        exec_prepare(pid, frame.regs.a0, frame.regs.a1)
    };
    let (attempts, triggered) = axalloc::failure::finish();
    let error = match result {
        Err(error) => error,
        Ok(_) => panic!("exec failure injection did not fail"),
    };
    let after = userspace::resources();
    let after_root = axhal::asm::read_user_page_table();
    assert_eq!(error, mini_abi::ENOMEM);
    assert!(triggered);
    assert_eq!(attempts, nth);
    assert_eq!(before, after);
    assert_eq!(root, after_root);
    assert_eq!(process::memory_state(pid), (root, slots));
    println!(
        "MINIOS ARCEOS exec rolled-back pid={pid} kind={kind} nth={nth} attempts={attempts} triggered=true window=cleared error={error} root_before={:#x} root_after={:#x} slots={slots} before_pages={} after_pages={} before_heap={} after_heap={}",
        root.as_usize(),
        after_root.as_usize(),
        before.0,
        after.0,
        before.1,
        after.1
    );
    Some(error)
}
