OUTPUT_ARCH(riscv)
ENTRY(_start)
SECTIONS {
    . = 0x80200000;
    skernel = .;
    stext = .;
    .text : { *(.text.entry) *(.text .text.*) }
    . = ALIGN(4096);
    etext = .;
    strampoline = .;
    .trampoline : { *(.trampoline) }
    ASSERT(SIZEOF(.trampoline) <= 4096, "trampoline exceeds one page")
    . = strampoline + 4096;
    etrampoline = .;
    srodata = .;
    .rodata : { *(.rodata .rodata.*) }
    . = ALIGN(4096);
    erodata = .;
    sdata = .;
    .data : { *(.data .data.*) *(.sdata .sdata.*) }
    . = ALIGN(4096);
    .bss (NOLOAD) : {
        sbss = .;
        *(.bss .bss.*) *(.sbss .sbss.*) *(COMMON)
        ebss = .;
    }
    . = ALIGN(4096);
    edata = .;
    stransition = .;
    .transition : { *(.transition) }
    ASSERT(SIZEOF(.transition) <= 4096, "transition exceeds one page")
    . = stransition + 4096;
    etransition = .;
    sheap = .;
    .heap (NOLOAD) : { *(.heap) }
    . = ALIGN(4096);
    eheap = .;
    sguard = .;
    . += 4096;
    eguard = .;
    .stack (NOLOAD) : { *(.stack) }
    . = ALIGN(4096);
    .emergency (NOLOAD) : { *(.emergency) }
    . = ALIGN(4096);
    ekernel = .;
    /DISCARD/ : { *(.eh_frame) }
}
