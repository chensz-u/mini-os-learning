.option norelax
.section .text.entry
.global _start
_start:
    mv s0, a0
    li a0, 0
    li a7, 214
    ecall
    mv s1, a0
    blez s1, failure
    li a0, 0x501000
    li a7, 214
    ecall
    li t0, 0x501000
    bne a0, t0, failure
    li a7, 220
    ecall
    bltz a0, failure
    beqz a0, child
    mv s2, a0
    li a1, 0x3ffffe
    li a7, 1004
    ecall
.if MODE == 4
    li t0, -12
    bne a0, t0, failure
    mv a0, s2
    li a1, 0x3ffffe
    li a7, 1004
    ecall
.endif
    bne a0, s2, failure
    li t0, 0x3ffffe
.if MODE == 4
    li t1, 37
.elseif MODE == 3
    li t1, -12
.else
    li t1, -11
.endif
    li t2, 4
1:  lbu t3, 0(t0)
    andi t4, t1, 255
    bne t3, t4, failure
    srli t1, t1, 8
    addi t0, t0, 1
    addi t2, t2, -1
    bnez t2, 1b
.if MODE == 4
    li a0, 0x4ffff8
    li a1, 184
    li a2, 1
    li a7, 1005
    ecall
    li t0, -12
    bne a0, t0, failure
    li a0, 0x4ffff8
    li a1, 184
    li a2, 1
    li a7, 1005
    ecall
    bnez a0, failure
    li t0, 0x4ffff8
    ld t1, 0(t0)
    li t2, 1
    bne t1, t2, failure
    ld t1, 48(t0)
    li t2, 0x501000
    bne t1, t2, failure
    ld t1, 72(t0)
    li t2, 4
    bne t1, t2, failure
    ld t1, 176(t0)
    bne t1, t2, failure
.endif
    # A successful user write after the child fault / failed kernel writeback.
    li t0, 0x500000
    li t1, 98
    sb t1, 0(t0)
    lbu t2, 0(t0)
    bne t1, t2, failure
    # A single mapped page straddles the byte break. Reject the complete
    # TaskInfo output range before its first byte can overwrite our sentinel.
    li a0, 0x500020
    li a7, 214
    ecall
    li t0, 0x500020
    bne a0, t0, failure
    li a0, 0
    li a1, 0x500000
    li a2, 1
    li a7, 1002
    ecall
    li t0, -14
    bne a0, t0, failure
    li t0, 0x500000
    lbu t1, 0(t0)
    li t2, 98
    bne t1, t2, failure
    li a0, -1
    li a1, 0x3ffffe
    li a7, 1004
    ecall
    li t0, -10
    bne a0, t0, failure
    li a0, 23
    j exit
child:
    li s3, 10000
poll:
    li a0, 0
    li a1, 0x30fff8
    li a2, 8
    li a7, 1002
    ecall
    bltz a0, failure
    li t0, 0x30fff8
2:  beqz a0, again
    ld t1, 0(t0)
    bne t1, s0, 3f
    ld t1, 16(t0)
    li t2, 4
    beq t1, t2, ready
3:  addi t0, t0, 56
    addi a0, a0, -1
    j 2b
again:
    addi s3, s3, -1
    beqz s3, failure
    li a7, 124
    ecall
    j poll
ready:
    li t0, 0x500000
.if MODE == 0
    li t1, 91
    sb t1, 0(t0)
    mv a0, s1
    li a7, 214
    ecall
    bne a0, s1, failure
    li t0, 0x500000
    lbu t1, 0(t0)
.elseif MODE == 1
    jr t0
.elseif MODE == 2
    li t0, 0x501000
    lbu t1, 0(t0)
.elseif MODE == 3
    sb zero, 0(t0)
.else
    li a0, 37
    j exit
.endif
failure:
    li a0, 183
exit:
    li a7, 93
    ecall
    j failure
.section .rodata
.quad 1
.section .data
.quad 1
.section .gate,"aw",@progbits
.quad 0
