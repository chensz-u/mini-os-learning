//! Start a single user session. Only a successfully loaded program reaches the scheduler.
use crate::{console, process, userspace};
use std::println;

type BootError = (&'static str, isize);

fn initial_program(name: &str) -> Result<userspace::LoadedProgram, BootError> {
    #[cfg(feature = "disk-shell")]
    let image = {
        crate::disk::mount().map_err(|e| ("mount", e))?;
        println!("MINIOS ARCEOS mounted easy-fs blocks=65536 size=512");
        crate::storage::read_program_at(&crate::storage::root(), name).map_err(|e| ("read", e))?
    };
    #[cfg(not(feature = "disk-shell"))]
    let image = crate::catalog::lookup(name).ok_or(("read", mini_abi::ENOENT))?;

    // Loading copies the segments. Release the disk buffer before starting the task.
    userspace::LoadedProgram::from_elf(&image).map_err(|e| ("load", e))
}

pub(super) fn run() -> Result<(), BootError> {
    console::init();
    let initial = if cfg!(feature = "disk-io-audit") {
        "io-init"
    } else {
        "shell"
    };
    let program = initial_program(initial)?;
    #[cfg(feature = "disk-io-audit")]
    warm_queues();
    let (_, status, _) = process::supervise(initial, program, Some(0)).map_err(|e| ("task", e))?;
    #[cfg(feature = "disk-shell")]
    crate::disk::sync().map_err(|e| ("sync", e))?;
    #[cfg(feature = "disk-io-audit")]
    println!("MINIOS ARCEOS console rx_irqs={}", console::irq_count());
    println!("MINIOS ARCEOS {initial} stopped status={status}");
    Ok(())
}

#[cfg(feature = "disk-io-audit")]
fn warm_queues() {
    // ArceOS keeps backing storage for its global child-event and exit queues.
    // Exercise the real queues before the guest records its strict I/O baseline.
    let warm = include_bytes!(concat!(env!("OUT_DIR"), "/process-specific.elf"));
    let cold = userspace::resources();
    process::run("io-queue-warmup", warm);
    let first = userspace::resources();
    process::run("io-queue-repeat", warm);
    let second = userspace::resources();
    assert_eq!(first, second, "second fork/wait changed warmed resources");
    println!(
        "MINIOS ARCEOS io queues cold_pages={} cold_heap={} warm_pages={} warm_heap={} repeat_pages={} repeat_heap={}",
        cold.0, cold.1, first.0, first.1, second.0, second.1
    );
}
