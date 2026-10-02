"""Substantive output assertions plus bounded QEMU execution, not a generic PASS match."""
import json
import pathlib
import subprocess
import sys
from build import build
from run import command
ROOT = pathlib.Path(__file__).resolve().parents[1]

def verify(case, text, rules):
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

def run(case, rules):
    build(case)
    proc = subprocess.Popen(command(), stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    timed_out = False
    try:
        output, _ = proc.communicate(timeout=rules.get("timeout", 15))
    except subprocess.TimeoutExpired:
        proc.kill()
        output, _ = proc.communicate()
        timed_out = True
    text = output.decode(errors="replace")
    logs = ROOT / "tests/logs"
    logs.mkdir(parents=True, exist_ok=True)
    (logs / f"{case}.log").write_text(text)
    live = rules.get("mode") == "observed-live"
    if timed_out and not live:
        raise AssertionError(f"{case}: timeout, see tests/logs/{case}.log")
    if live and not timed_out:
        raise AssertionError(f"{case}: expected a continuing user task")
    if proc.returncode != 0 and not (live and timed_out):
        raise AssertionError(f"{case}: QEMU exit {proc.returncode}, see tests/logs/{case}.log")
    verify(case, text, rules)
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
