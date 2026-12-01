#!/usr/bin/env bash
set -euo pipefail
cache="${MINIOS_ARCEOS_CACHE:-$HOME/.cache/minios-arceos}"
export RUSTUP_HOME="$cache/rustup"
export CARGO_HOME="$cache/cargo"
export RUSTUP_TOOLCHAIN=nightly-2025-05-20
export CARGO_TARGET_DIR="${MINIOS_ARCEOS_TARGET:-$cache/target}"
export CARGO_BUILD_JOBS=1
export PATH="$cache/tools/bin:$HOME/.cargo/bin:$PATH"
exec nice -n 19 "$@"
