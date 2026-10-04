# Identity-mapped at the same VA in both trees, U=0; no high-alias relocations.
# Context: 32 integers, sstatus, sepc (272 bytes).
# Transition extras: kernel/user satp, kernel sp, Rust handler, kernel stvec, gp/tp.
.section .trampoline,"ax"
.balign 16
.globl user_trap
user_trap:
    csrrw sp, sscratch, sp
    sd zero, 0(sp)
    sd ra, 8(sp)
    sd gp, 24(sp)
    sd tp, 32(sp)
    sd t0, 40(sp)
    sd t1, 48(sp)
    sd t2, 56(sp)
    sd s0, 64(sp)
    sd s1, 72(sp)
    sd a0, 80(sp)
    sd a1, 88(sp)
    sd a2, 96(sp)
    sd a3, 104(sp)
    sd a4, 112(sp)
    sd a5, 120(sp)
    sd a6, 128(sp)
    sd a7, 136(sp)
    sd s2, 144(sp)
    sd s3, 152(sp)
    sd s4, 160(sp)
    sd s5, 168(sp)
    sd s6, 176(sp)
    sd s7, 184(sp)
    sd s8, 192(sp)
    sd s9, 200(sp)
    sd s10, 208(sp)
    sd s11, 216(sp)
    sd t3, 224(sp)
    sd t4, 232(sp)
    sd t5, 240(sp)
    sd t6, 248(sp)
    csrr t0, sscratch
    sd t0, 16(sp)
    csrr t0, sstatus
    sd t0, 256(sp)
    csrr t0, sepc
    sd t0, 264(sp)
    ld t0, 272(sp)
    # No Rust or ordinary kernel access before the kernel satp + sfence.
    csrw satp, t0
    sfence.vma
    ld t0, 304(sp)
    csrw stvec, t0
    mv a0, sp
    ld t0, 296(sp)
    ld gp, 312(sp)
    ld tp, 320(sp)
    ld sp, 288(sp)
    jalr ra, 0(t0)
.globl enter_user
enter_user:
    # Task.ctx belongs to the task; stage its values before switching away.
    la t0, transition
    mv t1, a0
    mv t2, t0
    li t3, 34
1:  ld t4, 0(t1)
    sd t4, 0(t2)
    addi t1, t1, 8
    addi t2, t2, 8
    addi t3, t3, -1
    bnez t3, 1b
    mv sp, t0
    csrw sscratch, sp
    la t0, user_trap
    csrw stvec, t0
    ld t0, 256(sp)
    li t1, 0x40102
    not t1, t1
    and t0, t0, t1
    ori t0, t0, 32
    csrw sstatus, t0
    ld t0, 264(sp)
    csrw sepc, t0
    ld t0, 280(sp)
    # Last page-table switch: only the two transition pages remain accessible.
    csrw satp, t0
    sfence.vma
    ld ra, 8(sp)
    ld gp, 24(sp)
    ld tp, 32(sp)
    ld t0, 40(sp)
    ld t1, 48(sp)
    ld t2, 56(sp)
    ld s0, 64(sp)
    ld s1, 72(sp)
    ld a0, 80(sp)
    ld a1, 88(sp)
    ld a2, 96(sp)
    ld a3, 104(sp)
    ld a4, 112(sp)
    ld a5, 120(sp)
    ld a6, 128(sp)
    ld a7, 136(sp)
    ld s2, 144(sp)
    ld s3, 152(sp)
    ld s4, 160(sp)
    ld s5, 168(sp)
    ld s6, 176(sp)
    ld s7, 184(sp)
    ld s8, 192(sp)
    ld s9, 200(sp)
    ld s10, 208(sp)
    ld s11, 216(sp)
    ld t3, 224(sp)
    ld t4, 232(sp)
    ld t5, 240(sp)
    ld t6, 248(sp)
    ld sp, 16(sp)
    sret
.section .transition,"aw"
.balign 4096
.globl transition
transition:
    .zero 328
.section .text
.balign 16
.globl kernel_trap
kernel_trap:
    # Fatal S-mode trap: never use a possibly overflowing fault stack.
    la sp, emergency_top
    csrr a0, scause
    csrr a1, sepc
    csrr a2, stval
    csrr a3, sstatus
    csrr a4, satp
    la t0, kernel_double_fault
    csrw stvec, t0
    tail kernel_fault
kernel_double_fault:
    li a0, 33
    li a7, 1
    ecall
    li a7, 8
    ecall
2:  wfi
    j 2b
.section .emergency,"aw",@nobits
.balign 4096
.globl emergency_bottom
emergency_bottom:
    .space 16384
.globl emergency_top
emergency_top:
