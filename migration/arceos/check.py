"""Build and boot the pinned ArceOS migration baseline without attaching a disk."""
import argparse
import os
import datetime
import hashlib
import json
import re
from pathlib import Path
import subprocess
from process_acceptance import verify_process
from exec_acceptance import verify_exec
from cow_acceptance import verify_cow
from heap_acceptance import verify_heap
from firmware import FIRMWARE, FIRMWARE_SHA256

ROOT = Path(__file__).resolve().parents[2]
EXPECTED = [
    "MINIOS ARCEOS migration-v1 begin",
    "MINIOS ARCEOS core argc=3 empty=preserved errno=-22 integer=min",
    "MINIOS ARCEOS allocation bytes=4096 checksum=505160",
    "MINIOS ARCEOS tasks first=21 second=34 sum=55",
    "MINIOS ARCEOS migration-v1 complete",
]


def verify(text, exit_code, allocation_audit=False, fork_mode="cow", heap_rounds=1):
    if exit_code != 0:
        raise AssertionError(f"QEMU exited {exit_code}")
    if any(word in text.lower() for word in ["panic", "panicked", "exception", "page fault"]):
        raise AssertionError("unexpected runtime failure")
    rows = [line for line in text.splitlines() if line.startswith("MINIOS ARCEOS")]
    if rows[:4] != EXPECTED[:4] or rows[-1:] != EXPECTED[-1:]:
        raise AssertionError("missing, duplicate, reordered or incorrect migration evidence")
    if "MINIOS ARCEOS uspace-v1 complete" not in rows:
        raise AssertionError("missing userspace completion")
    end = rows.index("MINIOS ARCEOS uspace-v1 complete")
    verify_userspace(rows[4:end + 1])
    if "MINIOS ARCEOS process-v1 begin" not in rows:
        raise AssertionError("missing process phase")
    process_start = rows.index("MINIOS ARCEOS process-v1 begin")
    if allocation_audit:
        baseline = re.fullmatch(r"MINIOS ARCEOS user baseline pages=([0-9]+) heap=([0-9]+)", next(r for r in rows if r.startswith("MINIOS ARCEOS user baseline "))).groups()
        verify_allocation(rows[end + 1:process_start], baseline)
    elif rows[end + 1:process_start]:
        raise AssertionError("unexpected audit events in normal build")
    if "MINIOS ARCEOS exec-v1 begin" not in rows:
        raise AssertionError("missing exec phase")
    exec_start = rows.index("MINIOS ARCEOS exec-v1 begin")
    if fork_mode not in ("cow", "eager"):
        raise AssertionError("unknown fork mode")
    if "MINIOS ARCEOS cow-v1 begin" not in rows:
        raise AssertionError("missing COW phase")
    cow_start = rows.index("MINIOS ARCEOS cow-v1 begin")
    verify_process(rows[process_start:exec_start], allocation_audit, fork_mode)
    verify_exec(rows[exec_start:cow_start], allocation_audit, fork_mode)
    cow_end = next((i + 1 for i in range(cow_start, len(rows))
                    if rows[i] == 'MINIOS ARCEOS cow-v1 complete'), None)
    if cow_end is None:
        raise AssertionError('missing COW completion')
    baseline = verify_cow(rows[cow_start:cow_end], allocation_audit, fork_mode)
    verify_heap(rows[cow_end:-1], heap_rounds, fork_mode, baseline)


def verify_userspace(rows):
    position = 0
    seen_pids = set()

    def take(pattern):
        nonlocal position
        if position >= len(rows):
            raise AssertionError("missing userspace event")
        match = re.fullmatch("MINIOS ARCEOS " + pattern, rows[position])
        if not match:
            raise AssertionError(f"incorrect userspace event {position}: {rows[position]}")
        position += 1
        return match

    def task(case, access=None, address=None):
        launch = take(rf"user launch case={case} pid=([1-9][0-9]*) arg=(0x[0-9a-f]+)")
        pid, argument = int(launch[1]), int(launch[2], 16)
        if case == "kernel-read":
            if argument < 0xffffffc000000000:
                raise AssertionError("kernel probe must target the supervisor mapping")
            address = argument
        elif argument != pid:
            raise AssertionError("incorrect initial user argument")
        if pid in seen_pids:
            raise AssertionError("user task PID reused in this run")
        seen_pids.add(pid)
        if case in ("illegal", "break32", "break16", "privileged"):
            cause, status = (3, -5) if case.startswith("break") else (2, -4)
            trap = take(rf"user trap pid={pid} cause={cause} pc=(0x[0-9a-f]+) value=(0x[0-9a-f]+) status={status}")
            if not 0x10000 <= int(trap[1], 16) < 0x11000:
                raise AssertionError("trap PC outside probe text")
            take(rf"user collected case={case} pid={pid} status={status} calls=0 faults=1")
        elif access is None:
            for _ in range(2):
                take(rf"user syscall pid={pid} nr=172 result={pid}")
            take(rf"user syscall pid={pid} nr=9999 result=-38")
            take(rf"user exit pid={pid} status=23")
            take(rf"user collected case={case} pid={pid} status=23 calls=3 faults=0")
            if case in ("warmup", "preempt"):
                take(rf"user preemption pid={pid} request=1 response=2")
        else:
            take(rf"user fault pid={pid} access={access} address={address:#x} status=-11")
            take(rf"user collected case={case} pid={pid} status=-11 calls=0 faults=1")

    take("uspace-v1 begin")
    task("warmup")
    baseline = take(r"user baseline pages=([0-9]+) heap=([0-9]+)").groups()
    for case in ("truncated", "entry-data"):
        values = take(rf"user rejected case={case} error=InvalidInput pages=([0-9]+) heap=([0-9]+)").groups()
        if values != baseline:
            raise AssertionError(f"{case}: rejected ELF changed resources")
    for round_number in range(1, 9):
        take(rf"user round={round_number} begin")
        for case, access, address in [("ok", None, None), ("null-read", "read", 0),
                 ("text-write", "write", 0x10000), ("stack-execute", "execute", 0x7ffff0),
                 ("kernel-read", "read", None), ("preempt", None, None),
                 ("rust", None, None), ("illegal", None, None), ("break32", None, None),
                 ("break16", None, None), ("privileged", None, None), ("ok-after", None, None)]:
            task(case, access, address)
            values = take(rf"user resources case={case} pages=([0-9]+) heap=([0-9]+)").groups()
            if values != baseline:
                raise AssertionError(f"round {round_number} {case}: user task resources not restored")
        take(rf"user round={round_number} complete")
    take("uspace-v1 complete")
    if position != len(rows):
        raise AssertionError("unexpected extra userspace events")


def verify_allocation(rows, baseline):
    position = 0
    def take(pattern):
        nonlocal position
        if position >= len(rows): raise AssertionError("missing allocation evidence")
        match = re.fullmatch("MINIOS ARCEOS " + pattern, rows[position])
        if not match: raise AssertionError(f"allocation event {position}: {rows[position]}")
        position += 1
        return match
    take("allocation-v1 begin")
    for kind, count in [("page", 12), ("byte", 13)]:
        stable = take(rf"allocation baseline kind={kind} attempts={count} pages=([0-9]+) heap=([0-9]+)").groups()
        for nth in range(1, count + 1):
            got = take(rf"allocation failure kind={kind} nth={nth} attempts={nth} triggered=true error=Some\(NoMemory\) pages=([0-9]+) heap=([0-9]+) control=73").groups()
            if got != stable: raise AssertionError("allocation failure leaked resources")
            got = take(rf"allocation retry kind={kind} nth={nth} value=73 pages=([0-9]+) heap=([0-9]+)").groups()
            if got != stable: raise AssertionError("allocation retry leaked resources")
    for nth in range(1, 8):
        if take(rf"allocation backend nth={nth} attempts={nth} triggered=true error=NoMemory retry=abcdef pages=([0-9]+) heap=([0-9]+)").groups() != baseline:
            raise AssertionError("axmm backend rollback/retry leaked resources")
    for case, attempts, triggered in [("cancel", 3, "false"), ("entry-oom", 2, "true"), ("wrapper-oom", 3, "true")]:
        if take(rf"allocation capture case={case} attempts={attempts} triggered={triggered} drops=1 pages=([0-9]+) heap=([0-9]+)").groups() != baseline:
            raise AssertionError("cancelled task leaked captured resources")
    got = take(r"allocation-v1 complete pages=([0-9]+) heap=([0-9]+)").groups()
    if got != baseline or position != len(rows): raise AssertionError("allocation final resources/events")


def main(allocation_audit=False, eager_fork=False, heap_rounds=1):
    if not 1 <= heap_rounds <= 8192:
        raise ValueError('heap rounds must be between 1 and 8192')
    out = ROOT / "build/arceos"
    out.mkdir(parents=True, exist_ok=True)
    build = ["bash", "migration/arceos/build.sh"]
    build_started = datetime.datetime.now(datetime.timezone.utc).isoformat()
    current = {"command": build, "started_utc": build_started, "heap_rounds": heap_rounds,
               "qemu_started": False, "status": "building", "allocation_audit": allocation_audit,
               "fork_mode": "eager" if eager_fork else "cow"}
    (out / "result.json").write_text(json.dumps(current, indent=2))
    with (out / "build.log").open("w") as log:
        result = subprocess.run(build, cwd=ROOT, stdout=log, stderr=subprocess.STDOUT,
                                env=dict(os.environ, MINIOS_HEAP_ROUNDS=str(heap_rounds), MINIOS_ARCEOS_FEATURES=",".join(
                                    name for name, enabled in [("allocation-audit", allocation_audit), ("eager-fork", eager_fork)] if enabled)))
    (out / "build-result.json").write_text(json.dumps({"command": build, "exit": result.returncode,
        "started_utc": build_started, "ended_utc": datetime.datetime.now(datetime.timezone.utc).isoformat()}))
    if result.returncode != 0:
        current.update(status="build-failed", exit=result.returncode,
                       ended_utc=datetime.datetime.now(datetime.timezone.utc).isoformat())
        (out / "result.json").write_text(json.dumps(current, indent=2))
    result.check_returncode()
    current["status"] = "preparing-qemu"
    (out / "result.json").write_text(json.dumps(current, indent=2))
    binary = out / "arceos_riscv64-qemu-virt.bin"
    elf = binary.with_suffix(".elf")
    firmware = FIRMWARE
    if hashlib.sha256(firmware.read_bytes()).hexdigest() != FIRMWARE_SHA256:
        raise AssertionError("Run python3 migration/arceos/firmware.py: pinned firmware mismatch")
    command = ["qemu-system-riscv64", "-machine", "virt", "-m", "128M", "-smp", "1",
               "-bios", str(firmware), "-device", f"loader,file={binary},addr=0x80200000",
               "-nographic", "-no-reboot"]
    digest = lambda path: hashlib.sha256(path.read_bytes()).hexdigest()
    inputs = list((ROOT / "migration/arceos").glob("*.toml"))
    inputs += list((ROOT / "migration/arceos").glob("*.lock"))
    inputs += list((ROOT / "migration/arceos").glob("*.sh"))
    inputs += list((ROOT / "migration/arceos").glob("*.py"))
    inputs += list((ROOT / "migration/arceos/patches").glob("*"))
    overlay = json.loads((ROOT / "migration/arceos/patches/arceos.json").read_text())
    inputs += [ROOT / "third_party/arceos" / name for name in overlay["files"]]
    inputs += list((ROOT / "migration/arceos/src").rglob("*.rs"))
    inputs += list((ROOT / "migration/arceos/users").glob("*"))
    inputs += [ROOT / "migration/arceos/build.rs"]
    inputs += [p for p in (ROOT / "migration/arceos/vendor").rglob("*") if p.is_file()]
    inputs += [path for path in (ROOT / "migration/arceos/rust-user").rglob("*") if path.is_file()]
    inputs += list((ROOT / "learning-core/src").glob("*.rs")) + list((ROOT / "abi/src").glob("*.rs"))
    timeout = (60 if allocation_audit else 30) + (heap_rounds - 1) * 0.5
    record = {"command": command, "timeout_seconds": timeout, "started_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
              "elf_sha256": digest(elf), "binary_sha256": digest(binary), "firmware_sha256": digest(firmware),
              "upstream": subprocess.check_output(["git", "-C", str(ROOT / "third_party/arceos"),
                                                    "rev-parse", "HEAD"], text=True).strip(),
              "source": {str(p.relative_to(ROOT)): digest(p) for p in inputs},
              "allocation_audit": allocation_audit, "fork_mode": "eager" if eager_fork else "cow",
              "heap_rounds": heap_rounds, "disk_attached": False, "qemu_started": True, "status": "failed"}
    with (out / "serial.log").open("w") as log:
        process = subprocess.Popen(command, stdout=log, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
        try:
            process.wait(timeout=timeout)
            record["timed_out"] = False
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
            record["timed_out"] = True
    record["exit"] = process.returncode
    record["log_sha256"] = digest(out / "serial.log")
    try:
        verify((out / "serial.log").read_text(), process.returncode, allocation_audit, record["fork_mode"], heap_rounds)
        record["status"] = "passed"
    finally:
        record["ended_utc"] = datetime.datetime.now(datetime.timezone.utc).isoformat()
        (out / "result.json").write_text(json.dumps(record, indent=2))
    print(f"ArceOS verified: user isolation, fork/wait, exec/execv, COW and lazy heap; {heap_rounds} heap-model rounds, no disk attached")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--allocation-audit", action="store_true")
    parser.add_argument("--eager-fork", action="store_true")
    parser.add_argument("--heap-rounds", type=int, default=1, help="number of seeded user-process heap workloads (1..8192)")
    args = parser.parse_args()
    main(args.allocation_audit, args.eager_fork, args.heap_rounds)
