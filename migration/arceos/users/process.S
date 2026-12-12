.option norelax
.section .text.entry
.global _start
_start:
    mv s0, a0
.if MODE == 5
    li a7, 220
    ecall
    li s1, 138
    li t0, -12
    bne a0, t0, failed
    la t0, initialized
    ld t1, 0(t0)
    li t2, 73
    bne t1, t2, failed
.endif
    li s1, 131
.if MODE == 6
    li s4, 7
capacity_fork:
    li a7, 220
    ecall
    bltz a0, failed
    beqz a0, child
    mv s2, a0
    addi s4, s4, -1
    bnez s4, capacity_fork
    li a7, 220
    ecall
    li t0, -11
    bne a0, t0, failed
    j parent_wait
.endif
    li a7, 220
    ecall
    bltz a0, failed
    beqz a0, child
    mv s2, a0
.if MODE == 4
    li a0, 23
    j finish
.endif
.if MODE == 3
    addi sp, sp, -512
    li s3, 10000
preexited:
    call snapshot
    mv t0, sp
    mv t1, a0
1:  beqz t1, poll_again
    ld t2, 0(t0)
    bne t2, s2, 2f
    ld t2, 16(t0)
    li t3, 3
    beq t2, t3, parent_wait
2:  addi t0, t0, 56
    addi t1, t1, -1
    j 1b
poll_again:
    call pause
    j preexited
.endif
parent_wait:
    mv a0, s2
    li a1, 0x10000
    li a7, 1004
    ecall
    li s1, 132
    li t0, -14
    bne a0, t0, failed
.if MODE != 3
    mv a0, s2
    la a1, status
    li a7, 260
    ecall
    li t0, -11
    bne a0, t0, failed
.endif
.if MODE == 1
    li a0, -1
.else
    mv a0, s2
.endif
    la a1, status
    li a7, 1004
    ecall
    li s1, 133
    bne a0, s2, failed
    la t0, status
    lw t1, 0(t0)
.if MODE == 2
    li t2, -4
.else
    li t2, 37
.endif
    bne t1, t2, failed
    la t0, initialized
    ld t1, 0(t0)
    li t2, 73
    li s1, 134
    bne t1, t2, failed
.if MODE == 6
    li s4, 6
remaining_children:
    li a0, -1
    la a1, status
    li a7, 1004
    ecall
    blez a0, failed
    la t0, status
    lw t1, 0(t0)
    li t2, 37
    bne t1, t2, failed
    addi s4, s4, -1
    bnez s4, remaining_children
.endif
    li a0, -1
    la a1, status
    li a7, 1004
    ecall
    li t0, -10
    li s1, 135
    bne a0, t0, failed
    li a0, 23
    j finish
child:
    addi sp, sp, -512
    li s3, 10000
.if MODE == 4
    li a7, 172
    ecall
    mv s4, a0
.endif
.if MODE == 3
    j child_done
.endif
await_parent:
    call snapshot
    mv t0, sp
    mv t1, a0
1:  beqz t1, child_again
.if MODE == 4
    ld t2, 0(t0)
    bne t2, s4, 2f
    ld t2, 8(t0)
    beqz t2, child_done
.else
    ld t2, 0(t0)
    bne t2, s0, 2f
    ld t2, 16(t0)
    li t3, 4
    beq t2, t3, child_done
.endif
2:  addi t0, t0, 56
    addi t1, t1, -1
    j 1b
child_again:
    call pause
    j await_parent
child_done:
    la t0, initialized
    li t1, 99
    sd t1, 0(t0)
.if MODE == 2
    .word 0xffffffff
.endif
    li a0, 37
finish:
    li a7, 93
    ecall
    j finish
failed:
    mv a0, s1
    j finish
snapshot:
    li a0, 0
    mv a1, sp
    li a2, 8
    li a7, 1002
    ecall
    li s1, 136
    bltz a0, failed
    ret
pause:
    addi s3, s3, -1
    li s1, 137
    beqz s3, failed
    li a7, 124
    ecall
    ret

.section .rodata
.quad 42
.section .data
.balign 8
initialized: .quad 73
status: .word 0
.section .gate,"aw",@progbits
.quad 0, 0
.section .bss
.space 16
