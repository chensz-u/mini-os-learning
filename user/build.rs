use std::{env, fs, path::PathBuf};
fn main() {
    println!("cargo:rerun-if-env-changed=MINI_OS_CASE");
    println!("cargo:rustc-check-cfg=cfg(reg_entry)");
    if env::var("MINI_OS_CASE").as_deref() == Ok("T29") {
        println!("cargo:rustc-cfg=reg_entry");
    }
    println!("cargo:rerun-if-env-changed=USER_BASE");
    let base = env::var("USER_BASE").unwrap_or_else(|_| "0x10000".into());
    let script = format!("OUTPUT_ARCH(riscv)\nENTRY(_start)\nSECTIONS {{ . = {base}; .text : {{ *(.text.entry) *(.text .text.*) }} . = ALIGN(4096); .rodata : {{ *(.rodata .rodata.*) }} . = ALIGN(4096); .data : {{ *(.data .data.*) *(.sdata .sdata.*) }} . = ALIGN(4096); .bss : {{ *(.bss .bss.*) *(.sbss .sbss.*) }} /DISCARD/ : {{ *(.eh_frame) }} }}");
    let path = PathBuf::from(env::var("OUT_DIR").unwrap()).join("user.ld");
    fs::write(&path, script).unwrap();
    println!("cargo:rustc-link-arg=-T{}", path.display());
    println!("cargo:rustc-link-arg=--no-relax");
}
