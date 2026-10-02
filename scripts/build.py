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
    scenarios = {"T03": ["hello"], "T04": ["badsys"], "T05": ["batch_a", "fault", "breakpoint", "batch_d"],
                 "T06": ["yield_a", "yield_b"], "T07": ["spin", "peer"],
                 "T08": ["isolate_a", "isolate_b"], "T09": ["protect", "peer"], "T10": ["lifecycle", "exec_child"], "P01": ["orphan"]}
    file_case=case in ["T11","T12","shell"]
    file_programs=["shell","hello","sum","cat","writefile","fault","breakpoint","fscheck","lifecycle","exec_child","isolate_a","isolate_b","spin","peer","badsys"]
    if case not in scenarios and case not in ["T01","T02","T11","T12","shell"]:
        raise SystemExit(f"Unknown CASE: {case}")
    apps = file_programs if file_case else scenarios.get(case, [])
    target = pathlib.Path(env.get("CARGO_TARGET_DIR", ROOT / "target"))
    if not target.is_absolute():target=ROOT/target
    app_dir = BUILD / ("fs-apps" if file_case else "apps")
    app_dir.mkdir(exist_ok=True)
    for index, name in enumerate(apps):
        app_env = dict(env, USER_BASE=hex(0x81000000 + index * 0x40000) if case in ["T03","T04","T05","T06","T07"] else "0x10000")
        subprocess.run(["cargo", "build", "--locked", "-p", "mini-user", "--bin", name, "--release", "--target", TARGET], cwd=ROOT, env=app_env, check=True)
        shutil.copyfile(target / TARGET / "release" / name, app_dir / name)
        subprocess.run(["riscv64-linux-gnu-objcopy","--strip-debug",str(app_dir/name)],check=True)
    embedded=["shell"] if file_case else apps
    lines = [f'({json_name(name)}, include_bytes!({json_name(str(app_dir / name))})),\n' for name in embedded]
    (BUILD / "apps.rs").write_text("pub static APPS: &[(&str, &[u8])] = &[\n" + "".join(lines) + "];\n")
    subprocess.run(["cargo", "build", "--locked", "-p", "mini-os", "--release", "--target", TARGET], cwd=ROOT, env=env, check=True)
    shutil.copyfile(target / TARGET / "release" / "mini-os", BUILD / "kernel.elf")
    subprocess.run(["riscv64-linux-gnu-objcopy", "-O", "binary", str(BUILD / "kernel.elf"), str(BUILD / "kernel.bin")], check=True)

def json_name(value):
    import json
    return json.dumps(value, ensure_ascii=False)

if __name__ == "__main__":
    build(sys.argv[1] if len(sys.argv) > 1 else "T01")
