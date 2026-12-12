.option norelax
.section .text.entry
.global _start
_start:
.if MODE == 1
    .word 0xffffffff
.endif
    li t0, 2
    bne a0, t0, failed
    ld t0, 16(a1)
    bnez t0, failed
    ld t0, 8(a1)
    lbu t1, 0(t0)
    lbu t2, 1(t0)
    bnez t2, failed
    li t2, 49
    bltu t1, t2, failed
    li t2, 56
    bgtu t1, t2, failed
    la t0, initialized
    ld t2, 0(t0)
    li t3, 123
    bne t2, t3, failed
    li t2, 456
    sd t2, 0(t0)
    mv s0, t1
    li s1, 8
yield_loop:
    li a7, 124
    ecall
    addi s1, s1, -1
    bnez s1, yield_loop
    li t0, 49
    beq s0, t0, final_image
    addi s0, s0, -1
    la t0, digit
    sb s0, 0(t0)
    la a0, again
    li a1, 12
    j execute
final_image:
    la a0, final_command
    la a1, final_end
    sub a1, a1, a0
execute:
    li a7, 221
    ecall
failed:
    li a0, 154
    li a7, 93
    ecall
    j failed
.section .rodata
final_command: .ascii "exec-target 'two words' ''"
final_end:
.section .data
.balign 8
initialized: .quad 123
again: .ascii "exec-chain "
digit: .byte 56
.section .gate,"aw",@progbits
.quad 123, 0
