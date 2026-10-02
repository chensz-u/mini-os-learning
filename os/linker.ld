OUTPUT_ARCH(riscv)
ENTRY(_start)
SECTIONS {
    . = 0x80200000;
    skernel = .;
    .text : { *(.text.entry) *(.text .text.*) }
    . = ALIGN(4096);
    .rodata : { *(.rodata .rodata.*) }
    . = ALIGN(4096);
    .data : { *(.data .data.*) *(.sdata .sdata.*) }
    . = ALIGN(4096);
    .bss (NOLOAD) : {
        sbss = .;
        *(.bss .bss.*) *(.sbss .sbss.*) *(COMMON)
        ebss = .;
    }
    . = ALIGN(4096);
    .stack (NOLOAD) : { *(.stack) }
    . = ALIGN(4096);
    ekernel = .;
    /DISCARD/ : { *(.eh_frame) }
}
