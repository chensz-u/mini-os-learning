//! Only selected hardware-protection scenarios compile this module.
use core::arch::{asm, global_asm};
global_asm!(
    r#"
.section .text
.balign 8
.globl probe_store
probe_store:
    sd a1, 0(a0)
    ret
.globl probe_jump
probe_jump:
    jalr zero, 0(a0)
.globl probe_stack
probe_stack:
    mv sp, a0
.globl probe_stack_store
probe_stack_store:
    sd a1, 0(sp)
    ret
"#
);
static READ_ONLY: usize = 0x12345678;
pub fn run() {
    extern "C" {
        fn probe_store(at: usize, value: usize);
        fn probe_jump(at: usize);
        fn probe_stack(at: usize, value: usize);
        fn probe_stack_store();
    }
    let (target, pc, cause) = unsafe {
        match crate::CASE {
            "T24" => (probe_store as usize, probe_store as usize, 15),
            "T25" => (
                core::ptr::addr_of!(READ_ONLY) as usize,
                probe_store as usize,
                15,
            ),
            "T26" => {
                let code =
                    alloc::alloc::alloc(core::alloc::Layout::from_size_align(4096, 4096).unwrap());
                assert!(!code.is_null());
                (code as *mut u32).write_volatile(0x00008067); // ret, controlled RV64 instruction
                asm!("fence.i");
                (code as usize, code as usize, 12)
            }
            _ => {
                extern "C" {
                    static boot_stack_bottom: u8;
                }
                (
                    core::ptr::addr_of!(boot_stack_bottom) as usize - 8,
                    probe_stack_store as usize,
                    15,
                )
            }
        }
    };
    crate::println!(
        "[probe] before case={} cause={} pc={:#x} target={:#x}",
        crate::CASE,
        cause,
        pc,
        target
    );
    unsafe {
        if crate::CASE == "T26" {
            probe_jump(target);
        } else if crate::CASE == "T27" {
            probe_stack(target, 0);
        } else {
            let value = (target as *const usize).read_volatile();
            probe_store(target, value);
        }
    }
    crate::println!("[probe] AFTER unprotected");
    crate::sbi::shutdown();
}
