#![no_std]
#![no_main]
use core::arch::global_asm;
use mini_user::{vm_support::*, *};
global_asm!(
    r#"
.section .text
.balign 4
.globl user_probe_load
user_probe_load:
    ld a0,0(a0)
    ret
.globl user_probe_store
user_probe_store:
    sd zero,0(a0)
    ret
.globl user_probe_jump
user_probe_jump:
    jalr zero,0(a0)
"#
);
#[no_mangle]
pub extern "C" fn main(argc: usize, argv: usize) -> i32 {
    assert_eq!(argc, 6);
    let parent = getpid() as usize;
    let warm = fork();
    assert!(warm >= 0);
    if warm == 0 {
        exit(20);
    }
    reap(warm, 20);
    let baseline = memory();
    for i in 1..6 {
        let s = unsafe { arg(i, argc, argv).unwrap() };
        let at = usize::from_str_radix(s, 16).unwrap();
        for op in 0..3 {
            let pid = fork();
            assert!(pid >= 0);
            if pid == 0 {
                waiting(parent);
                extern "C" {
                    fn user_probe_load(at: usize);
                    fn user_probe_store(at: usize);
                    fn user_probe_jump(at: usize);
                }
                let pc = if op == 0 {
                    user_probe_load as usize
                } else if op == 1 {
                    user_probe_store as usize
                } else {
                    at
                };
                println!(
                    "USER protection before region={} op={} cause={} pc={:#x} target={:#x}",
                    i,
                    op,
                    [13, 15, 12][op],
                    pc,
                    at
                );
                unsafe {
                    match op {
                        0 => user_probe_load(at),
                        1 => user_probe_store(at),
                        _ => user_probe_jump(at),
                    }
                }
                panic!("protection AFTER");
            }
            reap(pid, -11);
            let now = memory();
            assert_eq!((now.frames, now.used), (baseline.frames, baseline.used));
            println!(
                "USER protection restored region={} op={} exit=-11 frames={} heap={}",
                i, op, now.frames, now.used
            );
        }
    }
    println!("USER protection complete operations=15");
    0
}
