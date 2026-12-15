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
use mini_vfs as storage;
mod userspace;

use core::time::Duration;
use learning_core::command::Command;
use std::{println, thread, vec::Vec};

#[cfg(feature = "user-shell")]
mod boot;

#[cfg(feature = "user-shell")]
#[unsafe(no_mangle)]
fn main() {
    process::init_word_timer();
    if let Err((stage, errno)) = boot::run() {
        println!("MINIOS ARCEOS boot failed stage={stage} errno={errno}");
    }
}

#[cfg(not(feature = "user-shell"))]
#[unsafe(no_mangle)]
fn main() {
    process::init_word_timer();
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
