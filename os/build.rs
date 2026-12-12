use std::{env, fs, path::PathBuf};
fn main() {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    println!(
        "cargo:rustc-link-arg=-T{}",
        root.join("linker.ld").display()
    );
    println!("cargo:rerun-if-changed=linker.ld");
    println!("cargo:rerun-if-env-changed=MINI_OS_CASE");
    println!("cargo:rerun-if-env-changed=FORK_MODE");
    let mode = env::var("FORK_MODE").unwrap_or_else(|_| "cow".into());
    assert!(matches!(mode.as_str(), "cow" | "eager"));
    println!("cargo:rerun-if-changed=../build/apps.rs");
    let case = env::var("MINI_OS_CASE").unwrap_or_else(|_| "T01".into());
    println!("cargo:rustc-check-cfg=cfg(timer_probe)");
    // Shell acceptance also needs uninterrupted command/result records.
    // Other lesson/test builds retain their timer observation.
    if !matches!(case.as_str(), "shell" | "T34" | "T38" | "T41") {
        println!("cargo:rustc-cfg=timer_probe");
    }
    println!("cargo:rustc-check-cfg=cfg(test_hooks)");
    println!("cargo:rustc-check-cfg=cfg(frame_audit)");
    println!("cargo:rustc-check-cfg=cfg(pipe_probe)");
    println!("cargo:rustc-check-cfg=cfg(file_probe)");
    println!("cargo:rustc-check-cfg=cfg(directory_probe)");
    if matches!(case.as_str(), "T39" | "T40" | "T41") {
        println!("cargo:rustc-cfg=directory_probe");
    }
    let probe = matches!(case.as_str(), "T36" | "T37" | "T38" | "T39" | "T40" | "T41");
    assert_eq!(
        probe,
        std::env::var_os("CARGO_FEATURE_FILE_PROBE").is_some(),
        "file-probe must match the selected scenario"
    );
    if probe {
        println!("cargo:rustc-cfg=file_probe");
    }
    println!("cargo:rustc-check-cfg=cfg(switch_probe)");
    if matches!(case.as_str(), "T28" | "T29") {
        println!("cargo:rustc-cfg=switch_probe");
    }
    println!("cargo:rustc-check-cfg=cfg(protection_probe)");
    if matches!(case.as_str(), "T24" | "T25" | "T26" | "T27") {
        println!("cargo:rustc-cfg=protection_probe");
    }
    if matches!(case.as_str(), "T19" | "T21" | "T33" | "T37" | "T39") {
        println!("cargo:rustc-cfg=frame_audit");
    }
    if matches!(case.as_str(), "T31" | "T32" | "T33" | "T35") {
        println!("cargo:rustc-cfg=pipe_probe");
    }
    if matches!(case.as_str(), "T16" | "T17") {
        println!("cargo:rustc-cfg=test_hooks");
    }
    fs::write(
        PathBuf::from(env::var("OUT_DIR").unwrap()).join("config.rs"),
        format!(
            "pub const CASE: &str = {case:?};\npub const FORK_EAGER: bool = {};\n",
            mode == "eager"
        ),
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
