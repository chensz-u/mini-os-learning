.option norelax
.section .text.entry
.global _start
_start:
    li s1, 111
.if MODE == 1
    ld t0, 0(zero)
    j failed
.elseif MODE == 2
    la t0, _start
    sd zero, 0(t0)
    j failed
.elseif MODE == 3
    addi sp, sp, -16
    li t0, 0x73
    sw t0, 0(sp)
    jr sp
.elseif MODE == 4
    ld t0, 0(a0)
    j failed
.elseif MODE == 6
    .word 0xffffffff
    j failed
.elseif MODE == 7
    .word 0x00100073
    j failed
.elseif MODE == 8
    c.ebreak
    j failed
.elseif MODE == 9
    csrr t0, satp
    j failed
.else
    mv s0, a0
    li s1, 101
    blez s0, failed
    addi sp, sp, -16
    sd s0, 0(sp)
    la t0, zeroed
    ld t1, 0(t0)
    li s1, 102
    bnez t1, failed
    ld t1, 8(t0)
    li s1, 103
    bnez t1, failed
    li t1, 55
    sd t1, 0(t0)
    la t2, constant
    ld t2, 0(t2)
    li t3, 42
    li s1, 104
    bne t2, t3, failed
    la t2, initialized
    ld t2, 0(t2)
    li t3, 73
    li s1, 105
    bne t2, t3, failed
    li a7, SYS_GETPID
    ecall
    li s1, 106
    bne a0, s0, failed
    li a7, SYS_GETPID
    ecall
    li s1, 107
    bne a0, s0, failed
.if MODE == 5
    li s2, 0x55aa
    li a2, 0x22bb
    li t3, 0x77cc
    la t0, gate
    li t1, 1
    sd t1, 0(t0)
    fence rw, rw
1:  ld t1, 8(t0)
    beqz t1, 1b
    fence r, rw
    li s1, 112
    li t2, 2
    bne t1, t2, failed
    li t2, 0x55aa
    bne s2, t2, failed
    li t2, 0x22bb
    bne a2, t2, failed
    li t2, 0x77cc
    bne t3, t2, failed
.endif
    li a7, 9999
    ecall
    li t0, ERR_NOSYS
    li s1, 108
    bne a0, t0, failed
    ld t0, 0(sp)
    li s1, 109
    bne t0, s0, failed
    la t0, zeroed
    ld t1, 0(t0)
    li t2, 55
    li s1, 110
    bne t1, t2, failed
    li a0, 23
    li a7, SYS_EXIT
    ecall
.endif
failed:
    mv a0, s1
    li a7, SYS_EXIT
    ecall
    j failed

.section .rodata
.balign 8
constant: .quad 42
.section .data
.balign 8
initialized: .quad 73
.section .bss
.balign 8
zeroed: .space 16
.section .gate,"aw",@progbits
.balign 8
gate: .quad 0, 0
