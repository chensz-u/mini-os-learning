use std::{env, fs, path::PathBuf};
fn main() {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    println!(
        "cargo:rustc-link-arg=-T{}",
        root.join("linker.ld").display()
    );
    println!("cargo:rerun-if-changed=linker.ld");
    println!("cargo:rerun-if-env-changed=MINI_OS_CASE");
    println!("cargo:rerun-if-changed=../build/apps.rs");
    let case = env::var("MINI_OS_CASE").unwrap_or_else(|_| "T01".into());
    println!("cargo:rustc-check-cfg=cfg(test_hooks)");
    if matches!(case.as_str(), "T16" | "T17") {
        println!("cargo:rustc-cfg=test_hooks");
    }
    fs::write(
        PathBuf::from(env::var("OUT_DIR").unwrap()).join("config.rs"),
        format!("pub const CASE: &str = {case:?};\n"),
    )
    .unwrap();
    let apps = root.join("../build/apps.rs");
    let content = if apps.exists() {
        fs::read_to_string(apps).unwrap()
    } else {
        "pub static APPS: &[(&str, &[u8])] = &[];".into()
    };
    fs::write(
        PathBuf::from(env::var("OUT_DIR").unwrap()).join("apps.rs"),
        content,
    )
    .unwrap();
}
