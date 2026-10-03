"""Substantive output assertions plus bounded QEMU execution, not a generic PASS match."""
import json
import pathlib
import subprocess
import sys
import os
import select
import time
from build import build
from run import command
ROOT = pathlib.Path(__file__).resolve().parents[1]

def verify(case, text, rules):
    text=text.replace("\r\n","\n")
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

def boot(case, rules, image=None, stdin=None, suffix=""):
    proc = subprocess.Popen(command(image), stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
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
    return text

def run(case,rules):
    if case == "T14":
        rounds = int(os.environ.get("MINI_OS_ROUNDS", "1000"))
        if not 1 <= rounds <= 10000:
            raise ValueError("MINI_OS_ROUNDS must be 1..10000")
        rules = dict(rules, required=[x.replace("rounds=1000", f"rounds={rounds}") for x in rules["required"]],
                     counts={"USER exec child exit=23": rounds})
    build(case)
    image=None
    if case in ["T11","T12","T13","T15","T16"]:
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
