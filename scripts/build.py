"""Build the selected real kernel. Tools run in Linux, not the simulated OS."""
import os
import json
import pathlib
import shutil
import subprocess
import sys
import hashlib

ROOT = pathlib.Path(__file__).resolve().parents[1]
TARGET = "riscv64gc-unknown-none-elf"
BUILD = ROOT / "build"
NORMAL_FILE_PROGRAMS = (
    "shell", "hello", "sum", "cat", "upper", "wc", "writefile", "fault",
    "breakpoint", "fscheck", "lifecycle", "exec_child", "isolate_a", "isolate_b",
    "spin", "peer", "badsys", "ls", "ps", "free", "capacity", "cowdemo",
    "heapdemo", "vmstat", "rm", "df", "mkdir", "rmdir", "pwd",
)

def checked_target(path):
    if path.is_symlink() or path.parent.is_symlink() or (path.exists() and not path.is_file()):
        raise ValueError(f"generated output is not a regular file: {path}")

def copy_generated(source, destination):
    checked_target(destination)
    shutil.copyfile(source, destination)

def record_build(case, env):
    # Bind compile inputs to both the diagnostic ELF and the bytes QEMU loads.
    path = BUILD / "kernel.build.json"
    checked_target(path)
    config = {key.lower(): env.get(key, default) for key, default in {
        "MINI_OS_ROUNDS": "1000", "MINI_OS_FD_ROUNDS": "8",
        "MINI_OS_FRAME_LIMIT": "0", "MINI_OS_FRAME_REPEATS": "2",
    }.items()}
    config.update(fork_mode=env["FORK_MODE"], pipe_capacity_bytes=1024)
    digest = lambda name: hashlib.sha256((BUILD / name).read_bytes()).hexdigest()
    path.write_text(json.dumps({"version": 1, "case": case,
                               "kernel_sha256": digest("kernel.elf"),
                               "binary_sha256": digest("kernel.bin"),
                               "config": config}, indent=2))

def prune_apps(app_dir, apps, manifest):
    # Missing or corrupt metadata grants no deletion rights. Validate the entire
    # manifest before deleting anything, including platform-independent leaf names.
    checked_target(manifest)
    if app_dir.is_symlink():
        raise ValueError(f"generated directory is a symlink: {app_dir}")
    previous = []
    try:
        recorded = json.loads(manifest.read_text())
        if isinstance(recorded, list) and all(
            isinstance(name, str) and name not in ("", ".", "..")
            and "/" not in name and "\\" not in name and "\0" not in name
            and pathlib.Path(name).name == name for name in recorded
        ):
            previous = recorded
    except (OSError, ValueError, UnicodeError):
        pass
    for name in set(previous) - set(apps):
        stale = app_dir / name
        if stale.is_file() and not stale.is_symlink():
            stale.unlink()
    manifest.write_text(json.dumps(apps))

def build(case):
    if BUILD.is_symlink():
        raise ValueError(f"generated directory is a symlink: {BUILD}")
    BUILD.mkdir(exist_ok=True)
    env = dict(os.environ, MINI_OS_CASE=case)
    env["FORK_MODE"] = env.get("FORK_MODE", "eager" if case in ["T16", "T19"] else "cow")
    if env["FORK_MODE"] not in ["cow", "eager"]: raise ValueError("FORK_MODE must be cow/eager")
    print(f"BUILD CASE={case} FORK_MODE={env['FORK_MODE']}", flush=True)
    scenarios = {"T03": ["hello"], "T04": ["badsys"], "T05": ["batch_a", "fault", "breakpoint", "batch_d"],
                 "T06": ["yield_a", "yield_b"], "T07": ["spin", "peer"],
                 "T08": ["isolate_a", "isolate_b"], "T09": ["protect", "peer"], "T10": ["lifecycle", "exec_child"], "P01": ["orphan"], "T14": ["stability", "exec_child"], "T17": ["waitcheck"], "T23": ["vmbench"], "T24": [], "T25": [], "T26": [], "T27": [], "T28": ["vmprotect"],
                 "T30": ["pipe_fd"], "T31": ["pipe_stress"], "T32": ["pipe_lifecycle"], "T33": ["pipe_failure"], "T34": [], "T35": [], "T36": [], "T37": [], "T38": [], "T39": [], "T40": [], "T41": []}
    file_case=case in ["T11","T12","T13","T15","T16","T18","T19","T20","T21","T22","T29","T30","T31","T32","T33","T34","T35","T36","T37","T38","T39","T40","T41","shell"]
    file_programs=list(NORMAL_FILE_PROGRAMS)
    if case in ["T15", "T16"]:
        file_programs.append({"T15": "filemodel", "T16": "failpaths"}[case])
    if case in ["T20", "T21", "T22"]:
        file_programs.extend([{ "T20": "vmcheck", "T21": "vmfail", "T22": "vmcombo"}[case], "vm_exec_check"])
    if case == "T29":
        file_programs.extend(["regcheck","reg_exec"])
    if case == "T19":
        file_programs.extend(["rollback_driver", "rollback_small", "rollback_large"])
    if case == "T18":
        file_programs.extend(["fd_lifecycle", "fd_exec_check"])
    if case == "T30":
        file_programs.append("pipe_fd")
    if case == "T31":
        file_programs.append("pipe_stress")
    if case == "T32":
        file_programs.extend(["pipe_lifecycle", "pipe_exec_check"])
    if case == "T33":
        file_programs.extend(["pipe_failure", "gateprobe"])
    if case == "T34":
        file_programs.append("argvcheck")
    if case == "T35":
        file_programs.append("wc_failure")
    if case == "T36":
        file_programs.extend(["unlinkcheck", "unlink_exec"])
    if case == "T37":
        file_programs.append("unlinkspace")
    if case == "T38":
        file_programs.extend(["unlinkshutdown", "unlinkverify"])
    if case == "T39":
        file_programs.extend(["directorycheck", "directory_exec"])
    if case == "T40":
        file_programs.append("directoryspace")
    if case == "T41":
        file_programs.extend(["directoryshutdown", "directoryverify"])
    if case not in scenarios and case not in ["T01","T02","T11","T12","T13","T15","T16","T18","T19","T20","T21","T22","T29","T30","T31","T32","T33","T34","T35","T36","T37","T38","T39","T40","T41","shell"]:
        raise SystemExit(f"Unknown CASE: {case}")
    apps = file_programs if file_case else scenarios.get(case, [])
    target = pathlib.Path(env.get("CARGO_TARGET_DIR", ROOT / "target"))
    if not target.is_absolute():target=ROOT/target
    app_dir = BUILD / ("fs-apps" if file_case else "apps")
    if app_dir.is_symlink():
        raise ValueError(f"generated directory is a symlink: {app_dir}")
    app_dir.mkdir(exist_ok=True)
    manifest = BUILD / (app_dir.name + ".manifest.json")
    for output in [BUILD / "apps.rs", BUILD / "kernel.elf", BUILD / "kernel.bin", BUILD / "kernel.build.json", manifest]:
        checked_target(output)
    for index, name in enumerate(apps):
        app_env = dict(env, USER_BASE=hex(0x81000000 + index * 0x40000) if case in ["T03","T04","T05","T06","T07"] else "0x10000")
        subprocess.run(["cargo", "build", "--locked", "-p", "mini-user", "--bin", name, "--release", "--target", TARGET], cwd=ROOT, env=app_env, check=True)
        copy_generated(target / TARGET / "release" / name, app_dir / name)
        subprocess.run(["riscv64-linux-gnu-objcopy","--strip-debug",str(app_dir/name)],check=True)
    embedded=[{"T13":"capacity","T15":"filemodel","T16":"failpaths","T18":"fd_lifecycle","T19":"rollback_driver","T20":"vmcheck","T21":"vmfail","T22":"vmcombo","T29":"regcheck","T30":"pipe_fd","T31":"pipe_stress","T32":"pipe_lifecycle","T33":"pipe_failure","T35":"wc_failure","T36":"unlinkcheck","T37":"unlinkspace","T38":"unlinkshutdown","T39":"directorycheck","T40":"directoryspace","T41":"directoryshutdown"}.get(case,"shell")] if file_case else apps
    lines = [f'({json_name(name)}, include_bytes!({json_name(str(app_dir / name))})),\n' for name in embedded]
    (BUILD / "apps.rs").write_text("pub static APPS: &[(&str, &[u8])] = &[\n" + "".join(lines) + "];\n")
    features = ["file-probe"] if case in {"T36", "T37", "T38", "T39", "T40", "T41"} else []
    if case == "T40":
        features.append("directory-test")
    kernel = ["cargo", "build", "--locked", "-p", "mini-os", "--release", "--target", TARGET]
    if features:
        kernel.extend(["--features", ",".join(features)])
    subprocess.run(kernel, cwd=ROOT, env=env, check=True)
    copy_generated(target / TARGET / "release" / "mini-os", BUILD / "kernel.elf")
    subprocess.run(["riscv64-linux-gnu-objcopy", "-O", "binary", str(BUILD / "kernel.elf"), str(BUILD / "kernel.bin")], check=True)
    # Only filenames recorded as generated by this builder are eligible for pruning.
    # Keep the manifest outside the packer's app directory, and prune after success.
    prune_apps(app_dir, apps, manifest)
    record_build(case, env)

def json_name(value):
    return json.dumps(value, ensure_ascii=False)

if __name__ == "__main__":
    build(sys.argv[1] if len(sys.argv) > 1 else "T01")
