"""Substantive output assertions plus bounded QEMU execution, not a generic PASS match."""
import json
import pathlib
import subprocess
import sys
import os
import select
import time
import re
import hashlib
import shutil
import datetime
from build import build
from run import command
ROOT = pathlib.Path(__file__).resolve().parents[1]

def sha256_file(path):
    digest = hashlib.sha256()
    with pathlib.Path(path).open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()

def source_fingerprint(repository):
    """Hash changed code/test inputs without generated build or documentation artifacts."""
    repository = pathlib.Path(repository)
    head = subprocess.run(["git", "-C", str(repository), "rev-parse", "HEAD"],
                          check=True, capture_output=True, text=True).stdout.strip()
    tracked = subprocess.run(["git", "-C", str(repository), "diff", "--name-only", "HEAD"],
                             check=True, capture_output=True, text=True).stdout.splitlines()
    untracked = subprocess.run(["git", "-C", str(repository), "ls-files", "--others", "--exclude-standard"],
                               check=True, capture_output=True, text=True).stdout.splitlines()
    allowed_suffixes = {".rs", ".py", ".json", ".ps1"}
    paths = sorted({name.replace("\\", "/") for name in tracked + untracked
                    if pathlib.PurePosixPath(name.replace("\\", "/")).suffix in allowed_suffixes
                    or name.replace("\\", "/") == "Makefile"})
    digest = hashlib.sha256()
    for name in paths:
        path = repository / pathlib.PurePosixPath(name)
        if path.is_file():
            digest.update(name.encode())
            digest.update(b"\0")
            digest.update(path.read_bytes())
            digest.update(b"\0")
    return {"head": head, "sha256": digest.hexdigest(), "files": paths}

def user_program_manifest(build_dir, image):
    app_name = "fs-apps" if image is not None else "apps"
    manifest = pathlib.Path(build_dir) / f"{app_name}.manifest.json"
    app_dir = pathlib.Path(build_dir) / app_name
    if not manifest.is_file():
        return []
    names = json.loads(manifest.read_text())
    return [{"name": name, "sha256": sha256_file(app_dir / name)} for name in names]

def build_configuration(binary):
    """No manifest means unknown, never a guess based on the runner environment."""
    config = dict.fromkeys(["fork_mode", "mini_os_rounds", "mini_os_fd_rounds",
                           "mini_os_frame_limit", "mini_os_frame_repeats", "pipe_capacity_bytes"])
    if binary is None:
        return config, {"status": "unknown", "reason": "no loader binary"}
    binary = pathlib.Path(binary)
    path = binary.parent / "kernel.build.json"
    if not path.exists():
        return config, {"status": "unknown", "reason": "no build manifest"}
    try:
        raw = path.read_bytes()
        record = json.loads(raw)
        values = record["config"]
        if (record["version"] != 1 or not isinstance(record["case"], str)
                or record["kernel_sha256"] != sha256_file(binary.with_suffix(".elf"))
                or record["binary_sha256"] != sha256_file(binary)
                or set(values) != set(config) or values["fork_mode"] not in ["cow", "eager"]
                or any(not isinstance(values[k], str) for k in config if k.startswith("mini_os_"))
                or type(values["pipe_capacity_bytes"]) is not int or values["pipe_capacity_bytes"] <= 0):
            raise ValueError("build manifest schema/hash mismatch")
        return values, {"status": "verified", "case": record["case"],
                        "manifest_sha256": hashlib.sha256(raw).hexdigest(),
                        "kernel_sha256": record["kernel_sha256"],
                        "binary_sha256": record["binary_sha256"]}
    except (OSError, ValueError, KeyError, TypeError):
        return config, {"status": "invalid", "reason": "unreadable or mismatched build manifest"}

def verify_t17_fault_wait(text):
    """Validate the bounded fault phase; other T17 waits retain their own rules."""
    lines = text.splitlines()
    start = "USER wait all-waiting idle-resumed=ok"
    end = "USER wait fault-exit rounds=16 status=-11 slots=reused resources=restored"
    if lines.count(start) != 1 or lines.count(end) != 1:
        raise AssertionError("T17: missing or duplicate fault-phase boundary")
    begin, finish = lines.index(start), lines.index(end)
    if begin >= finish:
        raise AssertionError("T17: reversed fault-phase boundaries")
    events = [line for line in lines[begin + 1:finish]
              if line.startswith(("[wait]", "[fault]", "[task]"))]
    if len(events) != 16 * 4:
        raise AssertionError("T17: expected 16 complete park/fault/exit/resume chains")
    parent = None
    children = set()
    for round_index in range(16):
        parked, fault, exited, resumed = events[round_index * 4:round_index * 4 + 4]
        park = re.fullmatch(r"\[wait\] parked parent=([1-9][0-9]*) child=([1-9][0-9]*)", parked)
        wake = re.fullmatch(r"\[wait\] resumed parent=([1-9][0-9]*) result=([1-9][0-9]*)", resumed)
        if not park or not wake or not re.fullmatch(
                r"\[fault\] waitcheck cause=2 pc=0x[0-9a-fA-F]+ address=0x[0-9a-fA-F]+", fault
        ) or exited != "[task] waitcheck exit=-11":
            raise AssertionError(f"T17: invalid fault chain at round {round_index + 1}")
        pid, child = park.groups()
        if wake.groups() != (pid, child) or pid == child or child in children:
            raise AssertionError(f"T17: PID mismatch/duplicate at round {round_index + 1}")
        if parent is not None and pid != parent:
            raise AssertionError("T17: fault rounds must use the same parent")
        parent = pid
        children.add(child)

def verify(case, text, rules):
    text=text.replace("\r\n","\n")
    if case in ["T24","T25","T26","T27","T28","T29"]:
        from kernel_acceptance import verify as verify_kernel
        verify_kernel(case,text)
    if case in ["T20", "T21", "T22", "T23"]:
        from vm_acceptance import verify as verify_vm
        verify_vm(case, text)
    if case in ["T30", "T31", "T32", "T33", "T34", "T35"]:
        from pipe_acceptance import verify as verify_pipe
        verify_pipe(case, text, rules)
    if case in ["T36", "T37", "T38"]:
        from unlink_acceptance import verify as verify_unlink
        verify_unlink(case, text, rules)
    if case in ["T39", "T40", "T41"]:
        from directory_acceptance import verify as verify_directory
        verify_directory(case,text,rules)
    if "USER PANIC" in text:
        raise AssertionError(f"{case}: unexpected user panic")
    for marker in rules["required"]:
        if marker not in text:
            raise AssertionError(f"{case}: missing {marker!r}")
    for marker in rules.get("forbidden", []):
        if marker in text:
            raise AssertionError(f"{case}: forbidden {marker!r}")
    cursor = 0
    for marker in rules.get("ordered", []):
        found = text.find(marker, cursor)
        if found < 0:
            raise AssertionError(f"{case}: wrong order, expected {marker!r}")
        cursor = found + len(marker)
    for marker,count in rules.get("counts",{}).items():
        if text.count(marker)!=count:
            raise AssertionError(f"{case}: expected {count} occurrences of {marker!r}, got {text.count(marker)}")
    if case == "T17":
        verify_t17_fault_wait(text)
    if case == "T19":
        from frame_acceptance import verify_frame_rollback
        verify_frame_rollback(text)
    if case == "T18":
        lines = text.splitlines()
        for marker, count in rules.get("counts", {}).items():
            if lines.count(marker) != count:
                raise AssertionError(f"T18: exact event count mismatch: {marker!r}")
        baseline = re.findall(r"^USER fd baseline frames=([0-9]+) heap=([0-9]+)$", text, re.M)
        finish = re.findall(r"^USER fd lifecycle rounds=([0-9]+) complete$", text, re.M)
        rows = re.findall(r"^USER fd round=([0-9]+) tasks=1 frames=([0-9]+) heap=([0-9]+) restored=ok$", text, re.M)
        if len(baseline) != 1 or len(finish) != 1 or not 1 <= int(finish[0]) <= 64:
            raise AssertionError("T18: invalid resource baseline or round count")
        rounds = int(finish[0])
        if rows != [(str(i), *baseline[0]) for i in range(rounds)]:
            raise AssertionError("T18: missing/mismatched per-round resources")
        cursor = text.index(f"USER fd baseline frames={baseline[0][0]} heap={baseline[0][1]}\n")
        expected = {
            "shared": ["[task] fd_lifecycle exit=21", "USER fd shared bytes=abc exit=21 implicit-close=ok"],
            "independent": ["USER fd independent bytes=ab/ab"],
            "parent-close": ["[task] fd_lifecycle exit=22", "USER fd parent-close old=b reused=ab closed=-9 exit=22"],
            "child-close": ["[task] fd_lifecycle exit=23", "USER fd child-close parent=c reused=a closed=-9 exit=23"],
            "exec": ["USER fd exec fd=3 byte=b write=-9 exit=24", "[task] fd_exec_check exit=24",
                     "USER fd exec-parent byte=c exit=24", "[task] fd_lifecycle exit=25",
                     "USER fd exec-failed=-2 child=b parent=c write=-9 exit=25"],
            "orphan": ["[task] fd_lifecycle exit=31", "USER fd orphan parent=0 byte=b write=-9 exit=32",
                       "[task] fd_lifecycle exit=32"],
        }
        warm = [line for line in text[:cursor].splitlines() if line in rules["counts"]]
        if warm != expected["exec"][:2]:
            raise AssertionError("T18: invalid warmup exec chain")
        phases = list(expected)
        for i in range(rounds):
            resource = f"USER fd round={i} tasks=1 frames={baseline[0][0]} heap={baseline[0][1]} restored=ok\n"
            for phase_index, phase in enumerate(phases):
                marker = f"USER fd phase {phase} round={i}\n"
                found = text.find(marker, cursor)
                if found < 0 or text.count(marker) != 1 or lines.count(marker.rstrip("\n")) != 1:
                    raise AssertionError(f"T18: invalid phase order/count: {phase} round={i}")
                cursor = found + len(marker)
                boundary = resource if phase == "orphan" else f"USER fd phase {phases[phase_index + 1]} round={i}\n"
                stop = text.find(boundary, cursor)
                if stop < 0:
                    raise AssertionError(f"T18: missing phase boundary: {phase} round={i}")
                events = [line for line in text[cursor:stop].splitlines() if line in rules["counts"]]
                if events != expected[phase]:
                    raise AssertionError(f"T18: wrong result/exit chain: {phase} round={i}")
            marker = resource
            found = text.find(marker, cursor)
            if found < 0:
                raise AssertionError(f"T18: resources before round completion: {i}")
            cursor = found + len(marker)
        if text.find(f"USER fd lifecycle rounds={rounds} complete\n", cursor) < 0:
            raise AssertionError("T18: completion before final resource check")

def boot(case, rules, image=None, stdin=None, suffix=""):
    started=datetime.datetime.now(datetime.timezone.utc).isoformat()
    image_path = pathlib.Path(image) if image is not None else None
    image_sha_before = sha256_file(image_path) if image_path and image_path.is_file() else None
    launch_command=command(image)
    launch_loaded=next((a.split('loader,file=',1)[1].split(',addr=',1)[0] for a in launch_command if a.startswith('loader,file=')),None)
    launch_kernel=pathlib.Path(launch_loaded).with_suffix('.elf') if launch_loaded else None
    launch_build=launch_kernel.parent if launch_kernel else ROOT/'build'
    try:
        launch_source=source_fingerprint(launch_build.parent)
    except (OSError,subprocess.CalledProcessError):
        launch_source={"head":None,"sha256":None,"files":[]}
    launch_programs=user_program_manifest(launch_build,image_path)
    # A build output can be replaced while the target runs. Hash and archive the
    # same pre-launch bytes, including when the process fails or times out.
    launch_kernel_bytes=launch_kernel.read_bytes() if launch_kernel else None
    launch_kernel_sha=hashlib.sha256(launch_kernel_bytes).hexdigest() if launch_kernel_bytes is not None else None
    config, build_provenance = build_configuration(launch_loaded)
    config["qemu_timeout_seconds"] = rules.get("timeout", 15)
    proc = subprocess.Popen(launch_command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    timed_out = False
    prefix = b""
    readiness_error = None
    deadline = time.monotonic() + rules.get("timeout", 15)
    try:
        if stdin:
            # Firmware and UART must be initialized before scripted keystrokes arrive.
            while b"[shell] user mode ready" not in prefix:
                remaining = deadline - time.monotonic()
                if remaining <= 0 or not select.select([proc.stdout], [], [], remaining)[0]:
                    raise subprocess.TimeoutExpired(proc.args, rules.get("timeout", 15))
                chunk = os.read(proc.stdout.fileno(), 4096)
                if not chunk:
                    readiness_error = f"{case}: exited before shell readiness"
                    break
                prefix += chunk
        output, _ = proc.communicate(input=stdin.encode() if stdin and not readiness_error else None, timeout=max(0.01, deadline-time.monotonic()))
    except subprocess.TimeoutExpired:
        proc.kill()
        output, _ = proc.communicate()
        timed_out = True
    text = (prefix + output).decode(errors="replace")
    logs = ROOT / "tests/logs"
    logs.mkdir(parents=True, exist_ok=True)
    (logs / f"{case}{suffix}.log").write_text(text)
    archived_kernel=logs/f"{case}{suffix}.kernel.elf"
    if launch_kernel_bytes is not None:
        archived_kernel.write_bytes(launch_kernel_bytes)
    image_sha_after = sha256_file(image_path) if image_path and image_path.is_file() else None
    source = launch_source
    (logs/f"{case}{suffix}.run.json").write_text(json.dumps({
        "case":case,"phase":rules.get("phase", suffix.lstrip("-")),"command":proc.args,
        "started_utc":started,"ended_utc":datetime.datetime.now(datetime.timezone.utc).isoformat(),
        "exit":proc.returncode,"timed_out":timed_out,"kernel_sha256":launch_kernel_sha,
        "user_programs":launch_programs,
        "image":image_path.name if image_path else None,"image_sha256_before":image_sha_before,
        "image_sha256_after":image_sha_after,"config":config,"source":source,
        "build_provenance":build_provenance,
        "log_sha256":hashlib.sha256((logs/f"{case}{suffix}.log").read_bytes()).hexdigest()},indent=2))
    # Every real launch is immutable evidence, including failures before verification.
    attempt=logs/'attempts'/f"{case}{suffix}"/started.replace(':','-').replace('+','_')
    attempt.mkdir(parents=True,exist_ok=False)
    for leaf in [f"{case}{suffix}.log",f"{case}{suffix}.run.json",f"{case}{suffix}.kernel.elf"]:
        if leaf.endswith(".kernel.elf") and launch_kernel_bytes is None:
            continue
        source_file=logs/leaf
        if source_file.is_file():shutil.copy2(source_file,attempt/leaf)
    if readiness_error:
        raise AssertionError(readiness_error)
    live = rules.get("mode") == "observed-live"
    if timed_out and not live:
        raise AssertionError(f"{case}: timeout, see tests/logs/{case}.log")
    if live and not timed_out:
        raise AssertionError(f"{case}: expected a continuing user task")
    if proc.returncode != 0 and not (live and timed_out):
        raise AssertionError(f"{case}: QEMU exit {proc.returncode}, see tests/logs/{case}.log")
    verify(case, text, rules)
    if case in ["T08","T09","T10","T11","T12","T13","T14","T15","T16","T17","T18","T19","T20","T21","T22","T23","T30","T31","T32","T33","P01"]:
        from kernel_acceptance import verify as verify_kernel
        verify_kernel(case,text)
    if case in ["T24","T25","T26","T27"]:
        from kernel_acceptance import verify_probe_elf
        verify_probe_elf(case,text,archived_kernel)
    return text

def run(case,rules):
    if case == "T19":
        limit = int(os.environ.get("MINI_OS_FRAME_LIMIT", "0"))
        repeats = int(os.environ.get("MINI_OS_FRAME_REPEATS", "2"))
        if not 0 <= limit <= 256 or repeats not in [1, 2]:
            raise ValueError("T19: limit must be 0..256 and repeats 1..2")
        rules = dict(rules, required=rules["required"] + [f"USER rollback plan repeats={repeats} limit={limit}"])
    if case == "T18":
        rounds = int(os.environ.get("MINI_OS_FD_ROUNDS", "8"))
        if not 1 <= rounds <= 64:
            raise ValueError("MINI_OS_FD_ROUNDS must be 1..64")
        rules = dict(rules, required=[m.replace("rounds=8", f"rounds={rounds}") for m in rules["required"]],
                     counts={m: rounds + 1 if n == 9 else rounds for m, n in rules["counts"].items()})
    if case == "T14":
        rounds = int(os.environ.get("MINI_OS_ROUNDS", "1000"))
        if not 1 <= rounds <= 10000:
            raise ValueError("MINI_OS_ROUNDS must be 1..10000")
        rules = dict(rules, required=[x.replace("rounds=1000", f"rounds={rounds}") for x in rules["required"]],
                     counts={"USER exec child exit=23": rounds})
    build(case)
    image=None
    if case in ["T11","T12","T13","T15","T16","T18","T19","T20","T21","T22","T29","T30","T31","T32","T33","T34","T35","T36","T37","T38","T39","T40","T41"]:
        image=ROOT/"build"/f"test-{case}.img"
        fixtures = ["--test-fixtures"] if case in ["T11", "T12"] else []
        subprocess.run([sys.executable,str(ROOT/"scripts/fs_image.py"),"--image",str(image),"--apps","build/fs-apps","--force"] + fixtures,check=True)
    if case=="T11":
        import hashlib
        combined=[];hashes=[]
        for index,stage in enumerate(rules["boots"],1):
            stage_rules=dict(rules,required=rules["required"]+stage["required"])
            combined.append(boot(case,stage_rules,image,stage["stdin"],f"-boot{index}"))
            hashes.append(hashlib.sha256(image.read_bytes()).hexdigest())
        if hashes[0]!=hashes[1]:
            raise AssertionError("T11: read-only restart unexpectedly changed the image")
        (ROOT/"tests/logs/T11.log").write_text("\n[host] SAME IMAGE RESTART\n".join(combined))
        (ROOT/"build/T11-persistence.json").write_text(json.dumps({"image":image.name,"sha256_after_write":hashes[0],"sha256_after_read":hashes[1]},indent=2))
    elif case in ["T34", "T38", "T41"]:
        import hashlib
        combined=[]
        hashes=[]
        for index,stage in enumerate(rules["boots"],1):
            stage_rules=dict(rules,required=rules["required"]+stage["required"],phase=stage["phase"])
            combined.append(boot(case,stage_rules,image,stage["stdin"],f"-boot{index}"))
            hashes.append(hashlib.sha256(image.read_bytes()).hexdigest())
        if case == "T38":
            from unlink_acceptance import verify_restart
            verify_restart(combined[0], combined[1])
        if case == "T41":
            from directory_acceptance import verify_restart
            verify_restart(combined[0],combined[1])
        if hashes[0] != hashes[1]:
            raise AssertionError(f"{case}: read-only restart unexpectedly changed the image")
        joined="\n[host] SAME IMAGE RESTART\n".join(combined)
        (ROOT/f"tests/logs/{case}.log").write_text(joined)
        (ROOT/f"build/{case}-persistence.json").write_text(json.dumps({"image":image.name,"sha256_after_write":hashes[0],"sha256_after_read":hashes[1]},indent=2))
        boot_records = [json.loads((ROOT / "tests/logs" / f"{case}-boot{index}.run.json").read_text())
                        for index in range(1, len(rules["boots"]) + 1)]
        (ROOT / f"tests/logs/{case}.run.json").write_text(json.dumps({
            "case": case, "status": "passed", "phases": [stage["phase"] for stage in rules["boots"]],
            "boots": [{"run_metadata": f"{case}-boot{index}.run.json",
                       "log": f"{case}-boot{index}.log", "phase": record["phase"],
                       "exit": record["exit"], "timed_out": record["timed_out"],
                       "kernel_sha256": record["kernel_sha256"],
                       "image_sha256_before": record["image_sha256_before"],
                       "image_sha256_after": record["image_sha256_after"]}
                      for index, record in enumerate(boot_records, 1)],
            "image": image.name, "image_sha256_before_suite": boot_records[0]["image_sha256_before"],
            "image_sha256_after_suite": boot_records[-1]["image_sha256_after"],
            "persistence_sha256_after_each_boot": hashes,
            "started_utc": boot_records[0]["started_utc"], "ended_utc": boot_records[-1]["ended_utc"],
            "config": boot_records[0]["config"], "source": boot_records[0]["source"],
            "log_sha256": hashlib.sha256((ROOT / f"tests/logs/{case}.log").read_bytes()).hexdigest()
        }, indent=2))
    else:
        text=rules.get("stdin","").replace("{long_line}","x"*300)
        boot(case,rules,image,text)
    print(f"{case}: verified", flush=True)
    return {"case": case, "status": "passed", "log": f"tests/logs/{case}.log"}

if __name__ == "__main__":
    rules = json.loads((ROOT / "tests/cases.json").read_text())
    selected = sys.argv[1] if len(sys.argv) > 1 else "all"
    cases = list(rules) if selected == "all" else [selected]
    (ROOT / "build").mkdir(exist_ok=True)
    result_file = ROOT / "build/results.json"
    results = []
    result_file.write_text("[]")
    for case in cases:
        try:
            results.append(run(case, rules[case]))
        except Exception as error:
            results.append({"case": case, "status": "failed", "error": str(error)})
            result_file.write_text(json.dumps(results, indent=2))
            raise
        result_file.write_text(json.dumps(results, indent=2))
