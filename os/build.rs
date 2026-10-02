use std::{env, fs, path::PathBuf};
fn main() {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    println!(
        "cargo:rustc-link-arg=-T{}",
        root.join("linker.ld").display()
    );
    println!("cargo:rerun-if-changed=linker.ld");
    println!("cargo:rerun-if-env-changed=MINI_OS_CASE");
    let case = env::var("MINI_OS_CASE").unwrap_or_else(|_| "T01".into());
    fs::write(
        PathBuf::from(env::var("OUT_DIR").unwrap()).join("config.rs"),
        format!("pub const CASE: &str = {case:?};\n"),
    )
    .unwrap();
}
