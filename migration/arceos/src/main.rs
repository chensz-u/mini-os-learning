#![no_std]
#![no_main]
#![feature(allocator_api)]

extern crate axstd as std;
#[cfg(all(feature = "user-shell", not(feature = "disk-shell")))]
mod catalog;
mod console;
mod cow;
mod cow_bench;
#[cfg(feature = "disk-shell")]
mod disk;
mod exec;
#[cfg(feature = "allocation-audit")]
mod heap_audit;
mod memory;
mod pipe;
mod process;
#[cfg(feature = "disk-shell")]
#[path = "../../../os/src/fs.rs"]
mod storage;
mod userspace;

use core::time::Duration;
use learning_core::command::Command;
use std::{println, thread, vec::Vec};

#[cfg(feature = "user-shell")]
#[unsafe(no_mangle)]
fn main() {
    console::init();
    let initial = if cfg!(feature = "disk-io-audit") {
        "io-init"
    } else {
        "shell"
    };
    #[cfg(feature = "disk-shell")]
    let image = {
        disk::mount().expect("mount MiniOS disk");
        println!("MINIOS ARCEOS mounted easy-fs blocks=65536 size=512");
        storage::read_program(initial).expect("load initial disk program")
    };
    #[cfg(not(feature = "disk-shell"))]
    let image = include_bytes!(concat!(env!("MINIOS_SHELL_APP_DIR"), "/shell"));
    #[cfg(feature = "disk-io-audit")]
    {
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
    let (_, status, _) = process::supervise(initial, image.as_slice(), Some(0));
    #[cfg(feature = "disk-shell")]
    disk::sync().expect("flush MiniOS disk");
    #[cfg(feature = "disk-io-audit")]
    println!("MINIOS ARCEOS console rx_irqs={}", console::irq_count());
    println!("MINIOS ARCEOS {initial} stopped status={status}");
}

#[cfg(not(feature = "user-shell"))]
#[unsafe(no_mangle)]
fn main() {
    println!("MINIOS ARCEOS migration-v1 begin");
    let command = Command::parse("echo 'hello MiniOS' \"\"").unwrap();
    let args = command.args();
    assert_eq!(command.len(), 3);
    assert_eq!(&args[..3], &["echo", "hello MiniOS", ""]);
    assert_eq!(mini_abi::EINVAL, -22);
    assert_eq!(
        learning_core::parse_i64("-9223372036854775808"),
        Ok(i64::MIN)
    );
    println!("MINIOS ARCEOS core argc=3 empty=preserved errno=-22 integer=min");

    let bytes: Vec<u8> = (0..4096).map(|i| (i % 251) as u8).collect();
    let checksum: usize = bytes.iter().map(|b| *b as usize).sum();
    assert_eq!(checksum, 505160);
    drop(bytes);
    println!("MINIOS ARCEOS allocation bytes=4096 checksum={checksum}");

    let first = thread::spawn(|| {
        thread::sleep(Duration::from_millis(20));
        21
    });
    let second = thread::spawn(|| 34);
    let second_result = second.join().unwrap();
    let first_result = first.join().unwrap();
    assert_eq!((first_result, second_result), (21, 34));
    println!(
        "MINIOS ARCEOS tasks first={first_result} second={second_result} sum={}",
        first_result + second_result
    );
    #[cfg(feature = "kernel-trap-audit")]
    unsafe {
        println!("MINIOS ARCEOS kernel trap control begin");
        core::arch::asm!(".word 0xffffffff", options(noreturn));
    }
    userspace::check();
    #[cfg(feature = "allocation-audit")]
    userspace::allocation_check();
    process::check();
    exec::check();
    cow::check();
    let baseline = userspace::resources();
    let rounds: u32 = option_env!("MINIOS_HEAP_ROUNDS")
        .unwrap_or("1")
        .parse()
        .expect("heap rounds");
    assert!((1..=8192).contains(&rounds));
    println!(
        "MINIOS ARCEOS heap-model begin rounds={rounds} steps=512 pages={} heap={}",
        baseline.0, baseline.1
    );
    for round in 1..=rounds {
        let seed = 0x6d2b79f5u32.wrapping_mul(round);
        println!("MINIOS ARCEOS heap-model round={round} seed={seed}");
        process::run_with_argument(
            "heap-model",
            include_bytes!(concat!(env!("OUT_DIR"), "/heap-model.elf")),
            Some(seed as usize),
        );
        assert_eq!(userspace::resources(), baseline);
        assert_eq!(memory::live_frames(), (0, 0));
        println!(
            "MINIOS ARCEOS heap-model recovered round={round} pages={} heap={}",
            baseline.0, baseline.1
        );
    }
    println!("MINIOS ARCEOS heap-model complete rounds={rounds}");
    println!("MINIOS ARCEOS migration-v1 complete");
}
