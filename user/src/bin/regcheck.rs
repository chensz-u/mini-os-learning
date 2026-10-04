#![no_std]
#![no_main]
use mini_user::{vm_support::*, *};
#[path = "../register_probe.rs"]
mod probe;
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let pid = getpid();
    assert_eq!(probe::check(GETPID, [123, 456, 789]), pid);
    println!("USER regs ecall preserved=31 return=pid");
    assert_eq!(probe::check(YIELD, [123, 456, 789]), 0);
    println!("USER regs yield preserved=31 return=0");
    let time: usize;
    unsafe {
        core::arch::asm!("rdtime {}",out(reg)time);
    }
    probe::check(usize::MAX - 2, [0, time + 2_000_000, 789]);
    println!("USER regs timer preserved=31 elapsed=bounded");
    let base = sbrk(PAGE as isize) as usize;
    assert_eq!(probe::check(usize::MAX, [123, base, 789]), 0);
    println!("USER regs lazy-fault preserved=31 retry=0");
    let child = probe::check(FORK, [123, 456, 789]);
    assert!(child >= 0);
    if child == 0 {
        println!("USER regs fork-child preserved=31 return=0");
        assert_eq!(probe::check(usize::MAX - 1, [123, base, 91]), 123);
        assert_eq!(unsafe { byte(base) }, 91);
        println!("USER regs cow-fault preserved=31 retry=91");
        exit(41);
    }
    println!("USER regs fork-parent preserved=31 child=positive");
    reap(child, 41);
    assert_eq!(unsafe { byte(base) }, 0);
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        waiting(pid as usize);
        exit(42);
    }
    let mut status = 0;
    println!("USER regs wait before child={}", child);
    assert_eq!(
        probe::check(
            WAITPID_BLOCK,
            [child as usize, &mut status as *mut i32 as usize, 0]
        ),
        child
    );
    assert_eq!(status, 42);
    println!("USER regs wait preserved=31 status=42");
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        assert_eq!(exec("reg_exec"), 0);
        panic!("exec returned");
    }
    reap(child, 43);
    println!("USER regs complete fork-child=41 exec=43 isolation=0");
    0
}
