.section .text.entry
.globl _start
_start:
    la sp, boot_stack_top
    call rust_main
1:  wfi
    j 1b
.section .stack,"aw",@nobits
.align 12
.globl boot_stack_bottom
boot_stack_bottom:
    .space 65536
.globl boot_stack_top
boot_stack_top:
