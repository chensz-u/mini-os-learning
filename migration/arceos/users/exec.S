.option norelax
.section .text.entry
.global _start
_start:
    mv s0, a0
    li s1, 151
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
.if MODE == 6
    li t2, -4
.else
    li t2, 37
.endif
    bne t1, t2, failed
    la t0, old_data
    ld t1, 0(t0)
    li t2, 73
    bne t1, t2, failed
    li a0, 23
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
.if MODE == 2 || MODE == 3 || MODE == 4
    li a0, 0x401000
    li a7, 214
    ecall
    li t0, 0x401000
    bne a0, t0, failed
    li t0, 0x3ffff0
    li t1, 73
    sb t1, 0(t0)
.endif
    li a7, 172
    ecall
    mv s4, a0
.if MODE == 1
    li a0, 0
    li a1, 1
    li a7, 221
    ecall
    li t0, -14
    bne a0, t0, failed
    la a0, command
    li a1, 256
    li a7, 221
    ecall
    li t0, -22
    bne a0, t0, failed
    la a0, missing
    li a1, 7
    li a7, 221
    ecall
    li t0, -2
    bne a0, t0, failed
    la a0, quote
    li a1, 1
    li a7, 221
    ecall
    li t0, -22
    bne a0, t0, failed
    la a0, invalid_utf8
    li a1, 1
    li a7, 221
    ecall
    li t0, -22
    bne a0, t0, failed
.endif
.if MODE == 3
    li a0, 0
    li a1, 1
    li a7, 1008
    ecall
    li t0, -14
    bne a0, t0, failed
    la a0, argv
    li a1, 0
    li a7, 1008
    ecall
    li t0, -22
    bne a0, t0, failed
    la a0, argv
    li a1, 17
    li a7, 1008
    ecall
    li t0, -22
    bne a0, t0, failed
    la a0, null_argv
    li a1, 1
    li a7, 1008
    ecall
    li t0, -14
    bne a0, t0, failed
    li a0, 0x7ffffc
    li a1, 1
    li a7, 1008
    ecall
    li t0, -14
    bne a0, t0, failed
    la a0, long_name_argv
    li a1, 1
    li a7, 1008
    ecall
    li t0, -36
    bne a0, t0, failed
    la a0, long_arg_argv
    li a1, 2
    li a7, 1008
    ecall
    li t0, -22
    bne a0, t0, failed
    la a0, utf8_argv
    li a1, 2
    li a7, 1008
    ecall
    li t0, -22
    bne a0, t0, failed
.endif
.if MODE == 2 || MODE == 4
.if MODE == 4
    la a0, argv
    li a1, 3
    li a7, 1008
.else
    la a0, command
    la a1, command_end
    sub a1, a1, a0
    li a7, 221
.endif
    ecall
    li t0, -12
    bne a0, t0, failed
.endif
    li a7, 172
    ecall
    bne a0, s4, failed
    la t0, old_data
    ld t1, 0(t0)
    li t2, 73
    bne t1, t2, failed
.if MODE == 2 || MODE == 3 || MODE == 4
    li a0, 0
    li a7, 214
    ecall
    li t0, 0x401000
    bne a0, t0, failed
    li t0, 0x3ffff0
    lbu t1, 0(t0)
    li t2, 73
    bne t1, t2, failed
.endif
    li s5, 10
retry_yield:
    li a7, 124
    ecall
    addi s5, s5, -1
    bnez s5, retry_yield
.if MODE == 7
    la a0, max_argv
    li a1, 16
    li a7, 1008
.elseif MODE == 3 || MODE == 4
    la a0, argv
    li a1, 3
    li a7, 1008
.else
    la a0, command
    la a1, command_end
    sub a1, a1, a0
    li a7, 221
.endif
    ecall
    li s1, 152
failed:
    mv a0, s1
finish:
    li a7, 93
    ecall
    j finish
.section .rodata
command:
.if MODE == 5
    .ascii "exec-chain 8"
.elseif MODE == 6
    .ascii "exec-fault"
.else
    .ascii "exec-target 'two words' ''"
.endif
command_end:
missing: .ascii "missing"
quote: .ascii "'"
invalid_utf8: .byte 255, 0
name: .asciz "exec-target"
words: .asciz "two words"
empty: .asciz ""
.balign 8
# The empty string in vector mode is supplied by a reserved, untouched heap page.
.if MODE == 3 || MODE == 4
argv: .quad name, words, 0x400000
.else
argv: .quad name, words, empty
.endif
null_argv: .quad 0
long_name_argv: .quad too_long
long_arg_argv: .quad name, too_long
utf8_argv: .quad name, invalid_utf8
max_argv: .quad name
.rept 15
.quad max_word
.endr
max_word: .fill 255, 1, 122
.byte 0
too_long: .fill 256, 1, 97
.byte 0
.section .data
.balign 8
old_data: .quad 73
status: .word 0
.section .gate,"aw",@progbits
.quad 73, 0
