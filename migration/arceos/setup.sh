#!/usr/bin/env bash
set -euo pipefail
here="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
bash "$here/env.sh" rustup toolchain install nightly-2025-05-20 --no-self-update --profile minimal --component rust-src,rustfmt --target riscv64gc-unknown-none-elf
bash "$here/env.sh" cargo install --locked --version 0.2.0 --root "${MINIOS_ARCEOS_CACHE:-$HOME/.cache/minios-arceos}/tools" axconfig-gen
bash "$here/env.sh" cargo install --locked --version 0.2.0 --root "${MINIOS_ARCEOS_CACHE:-$HOME/.cache/minios-arceos}/tools" cargo-axplat
# Upstream checks cargo install --list even when OBJCOPY is supplied explicitly.
bash "$here/env.sh" cargo install --locked --version 0.4.0 cargo-binutils
python3 "$here/firmware.py"
