use std::{env, path::PathBuf, process::Command};

fn checked(command: &mut Command) {
    let status = command.status().expect("start existing RISC-V binutils");
    assert!(status.success(), "user ELF build failed: {command:?}");
}

fn main() {
    println!("cargo:rustc-check-cfg=cfg(file_probe)");
    println!("cargo:rerun-if-env-changed=MINIOS_RUST_USER_ELF");
    println!("cargo:rerun-if-env-changed=MINIOS_RUST_COW_ELF");
    println!("cargo:rerun-if-env-changed=MINIOS_RUST_HEAP_ELF");
    println!("cargo:rerun-if-changed=users/probe.S");
    println!("cargo:rerun-if-changed=users/process.S");
    println!("cargo:rerun-if-changed=users/exec.S");
    println!("cargo:rerun-if-changed=users/exec-target.S");
    println!("cargo:rerun-if-changed=users/exec-chain.S");
    println!("cargo:rerun-if-changed=users/cow.S");
    println!("cargo:rerun-if-changed=users/heap.S");
    println!("cargo:rerun-if-changed=users/linker.ld");
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let rust_user =
        PathBuf::from(env::var_os("MINIOS_RUST_USER_ELF").expect("use migration/arceos/build.sh"));
    println!("cargo:rerun-if-changed={}", rust_user.display());
    std::fs::copy(rust_user, output.join("rust.elf")).expect("copy built Rust user ELF");
    let rust_cow =
        PathBuf::from(env::var_os("MINIOS_RUST_COW_ELF").expect("use migration/arceos/build.sh"));
    println!("cargo:rerun-if-changed={}", rust_cow.display());
    std::fs::copy(rust_cow, output.join("rust-cow.elf")).expect("copy built Rust COW program");
    let heap =
        PathBuf::from(env::var_os("MINIOS_RUST_HEAP_ELF").expect("use migration/arceos/build.sh"));
    println!("cargo:rerun-if-changed={}", heap.display());
    std::fs::copy(heap, output.join("heap-model.elf")).expect("copy built Rust heap model");
    for (name, mode) in [
        ("ok", 0),
        ("null-read", 1),
        ("text-write", 2),
        ("stack-execute", 3),
        ("kernel-read", 4),
        ("preempt", 5),
        ("illegal", 6),
        ("break32", 7),
        ("break16", 8),
        ("privileged", 9),
    ] {
        let object = output.join(format!("{name}.o"));
        checked(
            Command::new("riscv64-linux-gnu-as")
                .args(["-march=rv64imac", "-mabi=lp64", "--defsym"])
                .arg(format!("MODE={mode}"))
                .arg("--defsym")
                .arg(format!("SYS_GETPID={}", mini_abi::GETPID))
                .arg("--defsym")
                .arg(format!("SYS_EXIT={}", mini_abi::EXIT))
                .arg("--defsym")
                .arg(format!("ERR_NOSYS={}", mini_abi::ENOSYS))
                .args(["users/probe.S", "-o"])
                .arg(&object),
        );
        checked(
            Command::new("riscv64-linux-gnu-ld")
                .args(["--no-relax", "-T", "users/linker.ld", "-o"])
                .arg(output.join(format!("{name}.elf")))
                .arg(object),
        );
    }
    for (mode, name) in [
        "specific",
        "any",
        "fault-child",
        "preexited",
        "orphan",
        "fork-failure",
        "capacity",
    ]
    .iter()
    .enumerate()
    {
        let object = output.join(format!("process-{name}.o"));
        checked(
            Command::new("riscv64-linux-gnu-as")
                .args(["-march=rv64imac", "-mabi=lp64", "--defsym"])
                .arg(format!("MODE={mode}"))
                .args(["users/process.S", "-o"])
                .arg(&object),
        );
        checked(
            Command::new("riscv64-linux-gnu-ld")
                .args(["--no-relax", "-T", "users/linker.ld", "-o"])
                .arg(output.join(format!("process-{name}.elf")))
                .arg(object),
        );
    }
    for (name, source, mode) in [
        ("exec-command", "exec.S", 0),
        ("exec-invalid", "exec.S", 1),
        ("exec-oom", "exec.S", 2),
        ("exec-vector", "exec.S", 3),
        ("exec-vector-oom", "exec.S", 4),
        ("exec-chain-driver", "exec.S", 5),
        ("exec-fault-driver", "exec.S", 6),
        ("exec-vector-max", "exec.S", 7),
        ("exec-target", "exec-target.S", 0),
        ("exec-chain", "exec-chain.S", 0),
        ("exec-fault", "exec-chain.S", 1),
        ("heap-shrink", "heap.S", 0),
        ("heap-execute", "heap.S", 1),
        ("heap-bounds", "heap.S", 2),
        ("heap-fault-oom", "heap.S", 3),
        ("heap-wait-oom", "heap.S", 4),
        ("cow-copyout", "cow.S", 0),
        ("cow-wait-oom", "cow.S", 1),
        ("cow-fault-oom", "cow.S", 2),
        ("cow-readonly", "cow.S", 3),
    ] {
        let object = output.join(format!("{name}.o"));
        checked(
            Command::new("riscv64-linux-gnu-as")
                .args(["-march=rv64imac", "-mabi=lp64", "--defsym"])
                .arg(format!("MODE={mode}"))
                .arg(format!("users/{source}"))
                .arg("-o")
                .arg(&object),
        );
        checked(
            Command::new("riscv64-linux-gnu-ld")
                .args(["--no-relax", "-T", "users/linker.ld", "-o"])
                .arg(output.join(format!("{name}.elf")))
                .arg(object),
        );
    }
}
