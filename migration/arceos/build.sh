#!/usr/bin/env bash
set -euo pipefail
here="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../.." && pwd)"
target="${MINIOS_ARCEOS_TARGET:-${MINIOS_ARCEOS_CACHE:-$HOME/.cache/minios-arceos}/target}"
actual="$(git -C "$root/third_party/arceos" rev-parse HEAD)"
expected=7e52baa8bed7a9dbfc59acfb9e07d3f71551d651
if [[ "$actual" != "$expected" ]]; then
    echo "ArceOS revision mismatch: $actual (expected $expected)" >&2
    exit 1
fi
bash "$here/env.sh" bash -c '
    set -euo pipefail
    rustup run nightly-2025-05-20 rustc --version
    axconfig-gen --version | grep -Fx "axconfig-gen 0.2.0"
    cargo axplat --version | grep -Fx "cargo-axplat 0.2.0"
    cargo install --list | grep -Fx "cargo-binutils v0.4.0:"
' || { echo "Run bash migration/arceos/setup.sh to prepare the pinned local tools" >&2; exit 1; }
python3 "$here/overlay.py"
mkdir -p "$root/build/arceos"
user_target="$target/user"
bash "$here/env.sh" env RUSTFLAGS="-C link-arg=-T$here/rust-user/linker.ld -C link-arg=--no-relax" \
    cargo build --locked --manifest-path "$here/rust-user/Cargo.toml" \
    --target riscv64gc-unknown-none-elf --target-dir "$user_target" --release
export MINIOS_RUST_USER_ELF="$user_target/riscv64gc-unknown-none-elf/release/minios-user-probe"
export MINIOS_RUST_COW_ELF="$user_target/riscv64gc-unknown-none-elf/release/cow_process"
export MINIOS_RUST_HEAP_ELF="$user_target/riscv64gc-unknown-none-elf/release/heap_model"
features=",${MINIOS_ARCEOS_FEATURES:-},"
if [[ "$features" == *,user-shell,* || "$features" == *,disk-shell,* || "$features" == *,disk-io-audit,* ]]; then
    app_features=()
    if [[ "$features" == *,disk-io-audit,* ]]; then
        app_features+=(--features io-audit)
    fi
    bash "$here/env.sh" env RUSTFLAGS="-C link-arg=-T$here/rust-user/linker.ld -C link-arg=--no-relax" \
        cargo build --locked --manifest-path "$here/apps/Cargo.toml" \
        --target riscv64gc-unknown-none-elf --target-dir "$target/apps" --release "${app_features[@]}"
    export MINIOS_SHELL_APP_DIR="$target/apps/riscv64gc-unknown-none-elf/release"
fi
platform=$(bash "$here/env.sh" cargo axplat info --manifest-path "$here/Cargo.toml" -c axplat-riscv64-qemu-virt)
cd "$root/third_party/arceos"
exec bash "$here/env.sh" make -j1 ARCH=riscv64 SMP=1 BUS=mmio LOG=warn \
    PLAT_CONFIG="$platform" \
    APP_FEATURES="${MINIOS_ARCEOS_FEATURES:-}" \
    A="$here" TARGET_DIR="$target" \
    OUT_DIR="$root/build/arceos" OUT_CONFIG="$root/build/arceos/config.toml" \
    build_args="-Z unstable-options --locked --target riscv64gc-unknown-none-elf --target-dir $target --release" \
    OBJCOPY=riscv64-linux-gnu-objcopy build
