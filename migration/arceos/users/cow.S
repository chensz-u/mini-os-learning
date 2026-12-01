.option norelax
.section .text.entry
.global _start
_start:
    mv s0, a0
    li s1, 171
    li s4, 1
    li a7, 220
    ecall
    bltz a0, failed
    beqz a0, child
    mv s2, a0
.if MODE < 2
    li t0, 0x7fd000
    li t1, 99
    sd t1, 0(t0)
    li s4, 2
    li a7, 220
    ecall
    bltz a0, failed
    beqz a0, child
    mv s5, a0
    li t0, 0x7fd000
    li t1, 100
    sd t1, 0(t0)
.endif
    mv a0, s2
    li a1, 0x12ffe
    li a7, 1004
    ecall
.if MODE == 1
    li s1, 172
    li t0, -12
    bne a0, t0, failed
    call original
    mv a0, s2
    li a1, 0x12ffe
    li a7, 1004
    ecall
.endif
    li s1, 173
    bne a0, s2, failed
.if MODE == 2
    li s6, -12
.elseif MODE == 3
    li s6, -11
.else
    li s6, 37
.endif
    call status_value
.if MODE < 2
    mv a0, s5
    li a1, 0x12ffe
    li a7, 1004
    ecall
    bne a0, s5, failed
    li s6, 41
    call status_value
.endif
    la t0, initialized
    ld t1, 0(t0)
    li t2, 73
    bne t1, t2, failed
.if MODE < 2
    li t0, 0x7fd000
    ld t1, 0(t0)
    li t2, 100
    bne t1, t2, failed
.endif
    li a0, -1
    li a1, 0x12ffe
    li a7, 1004
    ecall
    li t0, -10
    bne a0, t0, failed
    li a0, 23
    j finish
child:
    addi sp, sp, -512
    li s3, 10000
poll:
    li a0, 0
    mv a1, sp
    li a2, 8
    li a7, 1002
    ecall
    bltz a0, failed
    mv t0, sp
    mv t1, a0
    li t4, 0
    li t5, 0
1:  beqz t1, scanned
    ld t2, 0(t0)
    bne t2, s0, 2f
    ld t3, 16(t0)
    li t6, 4
    bne t3, t6, 2f
    li t4, 1
2:  bne t2, s2, 3f
    li t5, 1
3:  addi t0, t0, 56
    addi t1, t1, -1
    j 1b
scanned:
    beqz t4, again
    li t0, 2
    bne s4, t0, ready
    bnez t5, again
ready:
.if MODE < 2
    li t0, 0x7fd000
    ld t1, 0(t0)
    li t2, 0
    li t3, 1
    beq s4, t3, 4f
    li t2, 99
4:  bne t1, t2, failed
.endif
    call original
.if MODE == 2
    la t0, initialized
    li t1, 99
    sd t1, 0(t0)
    j failed
.elseif MODE == 3
    li t0, 0x10000
    sd zero, 0(t0)
    j failed
.endif
    li a0, 37
    li t0, 2
    bne s4, t0, finish
    li a0, 41
    j finish
again:
    addi s3, s3, -1
    beqz s3, failed
    li a7, 124
    ecall
    j poll
original:
    li t0, 0x12ffe
    lbu t1, 0(t0)
    li t2, 0x55
    bne t1, t2, failed
    lbu t1, 1(t0)
    li t2, 0x66
    bne t1, t2, failed
    lbu t1, 2(t0)
    li t2, 0x77
    bne t1, t2, failed
    lbu t1, 3(t0)
    li t2, 0x88
    bne t1, t2, failed
    ret
status_value:
    li t0, 0x12ffe
    li t3, 4
    mv t2, s6
1:  lbu t1, 0(t0)
    andi t4, t2, 255
    bne t1, t4, failed
    srli t2, t2, 8
    addi t0, t0, 1
    addi t3, t3, -1
    bnez t3, 1b
    ret
failed:
    mv a0, s1
finish:
    li a7, 93
    ecall
    j finish
.section .rodata
.quad 42
.section .data
initialized: .quad 73
.space 4086
.byte 0x55, 0x66
.section .gate,"aw",@progbits
.byte 0x77, 0x88
