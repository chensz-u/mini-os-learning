.option norelax
.section .text.entry
.global _start
_start:
    li t0, 16
    beq a0, t0, max_arguments
    li t0, 3
    bne a0, t0, failed
    andi t0, sp, 15
    bnez t0, failed
    ld t0, 24(a1)
    bnez t0, failed
    ld a0, 0(a1)
    la a2, name
    call equal
    ld a0, 8(a1)
    la a2, words
    call equal
    ld t0, 16(a1)
    lbu t1, 0(t0)
    bnez t1, failed
    j arguments_done
max_arguments:
    andi t0, sp, 15
    bnez t0, failed
    ld t0, 128(a1)
    bnez t0, failed
    ld a0, 0(a1)
    la a2, name
    call equal
    li t3, 1
max_word_loop:
    slli t0, t3, 3
    add t0, a1, t0
    ld t0, 0(t0)
    li t4, 255
max_char_loop:
    lbu t1, 0(t0)
    li t2, 122
    bne t1, t2, failed
    addi t0, t0, 1
    addi t4, t4, -1
    bnez t4, max_char_loop
    lbu t1, 0(t0)
    bnez t1, failed
    addi t3, t3, 1
    li t0, 16
    bne t3, t0, max_word_loop
arguments_done:
    li a0, 0
    li a7, 214
    ecall
    li t0, 0x14000
    bne a0, t0, failed
    la t0, new_data
    ld t1, 0(t0)
    li t2, 123
    bne t1, t2, failed
    li a7, 172
    ecall
    mv s0, a0
    li s1, 32
yield_loop:
    li a7, 124
    ecall
    addi s1, s1, -1
    bnez s1, yield_loop
    li a7, 172
    ecall
    bne a0, s0, failed
    li a7, 220
    ecall
    bltz a0, failed
    beqz a0, child
    mv s2, a0
    la a1, status
    li a7, 1004
    ecall
    bne a0, s2, failed
    la t0, status
    lw t1, 0(t0)
    li t2, 41
    bne t1, t2, failed
    la t0, new_data
    ld t1, 0(t0)
    li t2, 123
    bne t1, t2, failed
    li a0, 37
    j finish
child:
    addi sp, sp, -512
    li s3, 10000
await_parent:
    li a0, 0
    mv a1, sp
    li a2, 8
    li a7, 1002
    ecall
    bltz a0, failed
    mv t0, sp
    mv t1, a0
1:  beqz t1, again
    ld t2, 0(t0)
    bne t2, s0, 2f
    ld t2, 16(t0)
    li t3, 4
    beq t2, t3, ready
2:  addi t0, t0, 56
    addi t1, t1, -1
    j 1b
again:
    addi s3, s3, -1
    beqz s3, failed
    li a7, 124
    ecall
    j await_parent
ready:
    la t0, new_data
    ld t1, 0(t0)
    li t2, 123
    bne t1, t2, failed
    li t1, 456
    sd t1, 0(t0)
    li a0, 41
    j finish
equal:
    lbu t0, 0(a0)
    lbu t1, 0(a2)
    bne t0, t1, failed
    beqz t0, 1f
    addi a0, a0, 1
    addi a2, a2, 1
    j equal
1:  ret
failed:
    li a0, 153
finish:
    li a7, 93
    ecall
    j finish
.section .rodata
name: .asciz "exec-target"
words: .asciz "two words"
.section .data
.balign 8
new_data: .quad 123
status: .word 0
.section .gate,"aw",@progbits
.quad 123, 0
