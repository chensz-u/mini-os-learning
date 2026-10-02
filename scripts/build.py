"""Build the selected real kernel. Tools run in Linux, not the simulated OS."""
import os
import pathlib
import shutil
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[1]
TARGET = "riscv64gc-unknown-none-elf"
BUILD = ROOT / "build"

def build(case):
    BUILD.mkdir(exist_ok=True)
    env = dict(os.environ, MINI_OS_CASE=case)
    subprocess.run(["cargo", "build", "-p", "mini-os", "--release", "--target", TARGET], cwd=ROOT, env=env, check=True)
    target = pathlib.Path(env.get("CARGO_TARGET_DIR", ROOT / "target"))
    shutil.copyfile(target / TARGET / "release" / "mini-os", BUILD / "kernel.elf")
    subprocess.run(["riscv64-linux-gnu-objcopy", "-O", "binary", str(BUILD / "kernel.elf"), str(BUILD / "kernel.bin")], check=True)

if __name__ == "__main__":
    build(sys.argv[1] if len(sys.argv) > 1 else "T01")
