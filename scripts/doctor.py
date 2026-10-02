"""Check the Linux development environment without printing personal paths."""

import hashlib
import pathlib
import platform
import shutil
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[1]
TARGET = "riscv64gc-unknown-none-elf"
RUST = "1.85.0"
FIRMWARE = ROOT / "bootloader" / "opensbi-riscv64.bin"
FIRMWARE_SHA256 = "8f67ffcb51092ed53f36ea9ac5add1dd760774ba112596edf43f27627814ee86"


def invoke(args):
    """Return a bounded command result; keep errors independent of host paths."""
    try:
        result = subprocess.run(
            args, cwd=ROOT, text=True, stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT, timeout=30, check=False,
        )
    except (OSError, subprocess.TimeoutExpired):
        return None
    return result if result.returncode == 0 else None


def main():
    failed = 0

    def report(ok, label, detail):
        nonlocal failed
        print(f"{'OK' if ok else 'FAIL'} {label}: {detail}")
        failed += int(not ok)

    report(platform.system() == "Linux", "host", platform.system())
    report(sys.version_info >= (3, 8), "python3", platform.python_version())
    commands = [
        "rustup", "rustc", "cargo", "make", "git", "rg", "qemu-system-riscv64",
        "riscv64-linux-gnu-objcopy", "riscv64-linux-gnu-readelf",
        "riscv64-linux-gnu-nm", "gdb-multiarch",
    ]
    for name in commands:
        if shutil.which(name) is None:
            report(False, name, "missing; see docs/environment.md")
            continue
        result = invoke([name, "--version"])
        if result is None or not result.stdout.strip():
            report(False, name, "version check failed")
            continue
        version = result.stdout.strip().splitlines()[0]
        correct = name not in ("rustc", "cargo") or version.split()[1] == RUST
        report(correct, name, version if correct else f"expected {RUST}")

    if shutil.which("rustup") is not None:
        result = invoke(["rustup", "target", "list", "--installed"])
        installed = result is not None and TARGET in result.stdout.splitlines()
        report(installed, "target", TARGET if installed else f"missing {TARGET}")

    if FIRMWARE.is_file():
        digest = hashlib.sha256(FIRMWARE.read_bytes()).hexdigest()
        report(digest == FIRMWARE_SHA256, "firmware SHA256", digest)
    else:
        report(False, "firmware", "missing bootloader/opensbi-riscv64.bin")
    print(f"doctor: {'ready' if failed == 0 else str(failed) + ' check(s) failed'}")
    return 0 if failed == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
