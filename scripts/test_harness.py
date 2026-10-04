"""Regression tests for real subprocess readiness, evidence, and timeout handling."""
import pathlib
import json
import runpy
import sys
import tempfile
import unittest
from unittest.mock import patch
import test as runner

class T17EvidenceTests(unittest.TestCase):
    def setUp(self):
        self.rules = json.loads((runner.ROOT / "tests/cases.json").read_text())["T17"]
        self.start = "USER wait all-waiting idle-resumed=ok"
        self.end = "USER wait fault-exit rounds=16 status=-11 slots=reused resources=restored"
        prefix = [m for m in self.rules["required"] if m not in (self.start, self.end)]
        self.events = []
        for child in range(12, 28):
            self.events.extend([
                f"[wait] parked parent=1 child={child}",
                "[fault] waitcheck cause=2 pc=0x10000 address=0x0",
                "[task] waitcheck exit=-11",
                f"[wait] resumed parent=1 result={child}",
            ])
        self.prefix = "\n".join(prefix) + "\n" + self.start + "\n"

    def log(self, events=None):
        return self.prefix + "\n".join(self.events if events is None else events) + "\n" + self.end + "\n"

    def test_valid_synthetic_chain(self):
        runner.verify("T17", self.log(), self.rules)

    def test_rejects_cause_prefix(self):
        with self.assertRaises(AssertionError):
            runner.verify("T17", self.log().replace("cause=2 ", "cause=20 "), self.rules)

    def test_rejects_missing_wait_events(self):
        with self.assertRaises(AssertionError):
            runner.verify("T17", self.log([e for e in self.events if not e.startswith("[wait]")]), self.rules)

    def test_rejects_corrupt_chains(self):
        variants = {}
        for label, index, value in [
            ("wrong parent", 3, "[wait] resumed parent=9 result=12"),
            ("wrong child", 3, "[wait] resumed parent=1 result=99"),
            ("wrong exit", 2, "[task] waitcheck exit=-10"),
            ("wrong cause", 1, "[fault] waitcheck cause=20 pc=0x10000 address=0x0"),
            ("parent is child", 0, "[wait] parked parent=12 child=12"),
        ]:
            events = self.events.copy()
            events[index] = value
            variants[label] = self.log(events)
        swapped = self.events.copy()
        swapped[0], swapped[1] = swapped[1], swapped[0]
        variants["out of order"] = self.log(swapped)
        variants["missing exit"] = self.log(self.events[:2] + self.events[3:])
        variants["duplicate resume"] = self.log(self.events[:4] + [self.events[3]] + self.events[4:])
        variants["reused child PID"] = self.log(self.events[:4] + self.events[:4] + self.events[8:])
        changed_parent = self.events.copy()
        changed_parent[4] = "[wait] parked parent=9 child=13"
        changed_parent[7] = "[wait] resumed parent=9 result=13"
        variants["different parent across rounds"] = self.log(changed_parent)
        variants["duplicate boundary"] = self.log() + self.end + "\n"
        variants["missing boundary"] = self.log().replace(self.start + "\n", "")
        variants["extra fault"] = self.log() + "[fault] unexpected cause=15\n"
        variants["user panic"] = self.log() + "USER PANIC\n"
        variants["kernel panic"] = self.log() + "KERNEL PANIC\n"
        for label, text in variants.items():
            with self.subTest(label=label), self.assertRaises(AssertionError):
                runner.verify("T17", text, self.rules)

def fd_evidence(rounds):
    """Literal transcript based on user-program order, independent of verifier."""
    rules = json.loads((runner.ROOT / "tests/cases.json").read_text())["T18"]
    rules = dict(rules, required=[m.replace("rounds=8", f"rounds={rounds}") for m in rules["required"]],
                 counts={m: rounds + 1 if n == 9 else rounds for m, n in rules["counts"].items()})
    text = "USER fd exec fd=3 byte=b write=-9 exit=24\n[task] fd_exec_check exit=24\n"
    text += "USER fd baseline frames=7 heap=12345\n"
    for i in range(rounds):
        text += f"""USER fd phase shared round={i}
[task] fd_lifecycle exit=21
USER fd shared bytes=abc exit=21 implicit-close=ok
USER fd phase independent round={i}
USER fd independent bytes=ab/ab
USER fd phase parent-close round={i}
[task] fd_lifecycle exit=22
USER fd parent-close old=b reused=ab closed=-9 exit=22
USER fd phase child-close round={i}
[task] fd_lifecycle exit=23
USER fd child-close parent=c reused=a closed=-9 exit=23
USER fd phase exec round={i}
USER fd exec fd=3 byte=b write=-9 exit=24
[task] fd_exec_check exit=24
USER fd exec-parent byte=c exit=24
[task] fd_lifecycle exit=25
USER fd exec-failed=-2 child=b parent=c write=-9 exit=25
USER fd phase orphan round={i}
[task] fd_lifecycle exit=31
USER fd orphan parent=0 byte=b write=-9 exit=32
[task] fd_lifecycle exit=32
USER fd round={i} tasks=1 frames=7 heap=12345 restored=ok
"""
    text += f"USER fd lifecycle rounds={rounds} complete\n[task] fd_lifecycle exit=0\n[resource] all user frames reclaimed\nRESULT T18 complete\n"
    return rules, text

class T18StageTests(unittest.TestCase):
    def test_valid_one_and_two_rounds_with_timer(self):
        for rounds in [1, 2]:
            rules, text = fd_evidence(rounds)
            runner.verify("T18", text.replace("\n", "\n[timer] tick=999\n"), rules)

    def test_rejects_results_before_all_stages(self):
        rules, text = fd_evidence(2)
        lines = text.splitlines()
        events = [line for line in lines if line in rules["counts"]]
        rest = [line for line in lines if line not in rules["counts"]]
        with self.assertRaises(AssertionError):
            runner.verify("T18", "\n".join(events + rest) + "\n", rules)

    def test_rejects_phase_and_round_moves(self):
        rules, text = fd_evidence(2)
        shared = "USER fd shared bytes=abc exit=21 implicit-close=ok\n"
        independent = "USER fd independent bytes=ab/ab\n"
        warm = "USER fd exec fd=3 byte=b write=-9 exit=24\n[task] fd_exec_check exit=24\n"
        formal_missing = text.replace("USER fd phase exec round=0\n" + warm, "USER fd phase exec round=0\n", 1)
        exit_line = "[task] fd_lifecycle exit=32\n"
        orphan_result = "USER fd orphan parent=0 byte=b write=-9 exit=32\n"
        variants = {
            "wrong phase": text.replace(shared, "", 1).replace("USER fd phase exec round=0\n", shared + "USER fd phase exec round=0\n", 1),
            "cross-round": text.replace(shared, "", 1).replace("USER fd phase shared round=1\n", "USER fd phase shared round=1\n" + shared, 1),
            "missing then compensated": text.replace(independent, "", 1).replace("USER fd phase parent-close round=1\n", independent + "USER fd phase parent-close round=1\n", 1),
            "exit before result": text.replace(orphan_result + exit_line, exit_line + orphan_result, 1),
            "duplicate": text.replace(shared, shared + shared, 1),
            "warmup replaces formal": warm + formal_missing,
            "non-line phase boundary": text.replace("USER fd phase shared round=0", "prefix USER fd phase shared round=0"),
        }
        for label, bad in variants.items():
            with self.subTest(label=label), self.assertRaises(AssertionError):
                runner.verify("T18", bad, rules)

class HarnessTests(unittest.TestCase):
    def test_fd_resource_and_phase_evidence(self):
        rules, text = fd_evidence(1)
        end = "USER fd lifecycle rounds=1 complete"
        phases = [f"USER fd phase {p} round=0" for p in
                  ["shared", "independent", "parent-close", "child-close", "exec", "orphan"]]
        runner.verify("T18", text, rules)
        for label, bad in [
            ("heap drift", text.replace("tasks=1 frames=7 heap=12345", "tasks=1 frames=7 heap=12346")),
            ("missing phase", text.replace(phases[2] + "\n", "")),
            ("wrong content", text.replace("bytes=ab/ab", "bytes=ab/ac")),
            ("wrong status", text.replace("exit=32", "exit=33")),
            ("extra field suffix", text.replace("bytes=ab/ab", "bytes=ab/abX")),
            ("early completion", end + "\n" + text.replace(end + "\n", "")),
        ]:
            with self.subTest(label=label), self.assertRaises(AssertionError):
                runner.verify("T18", bad, rules)

    def test_file_probes_reject_manual_run_before_launch(self):
        for case in ["T15", "T16", "T18", "T19", "T20", "T21", "T22", "T29"]:
            with self.subTest(case=case), patch.object(sys, "argv", ["run.py", case]), \
                    patch("subprocess.run") as launch:
                with self.assertRaises(SystemExit) as stopped:
                    runpy.run_path(str(runner.ROOT / "scripts/run.py"), run_name="__main__")
                self.assertIn(f"make test CASE={case}", str(stopped.exception))
                launch.assert_not_called()

    def test_fd_probe_rejects_debug_before_launch(self):
        for case in ["T18", "T19", "T20", "T21", "T22", "T29"]:
            with self.subTest(case=case), patch.object(sys, "argv", ["run.py", case, "--debug"]), patch("subprocess.run") as launch:
                with self.assertRaises(SystemExit) as stopped:
                    runpy.run_path(str(runner.ROOT / "scripts/run.py"), run_name="__main__")
                self.assertIn(f"make test CASE={case}", str(stopped.exception))
                launch.assert_not_called()

    def invoke(self, source, rules, stdin):
        with tempfile.TemporaryDirectory() as folder:
            root = pathlib.Path(folder)
            command = [sys.executable, "-u", "-c", source]
            with patch.object(runner, "ROOT", root), patch.object(runner, "command", return_value=command):
                try:
                    result = runner.boot("regression", rules, stdin=stdin)
                    error = None
                except AssertionError as exc:
                    result, error = None, str(exc)
                log = (root / "tests/logs/regression.log").read_text()
            return result, error, log

    def test_exit_before_readiness_keeps_log(self):
        result, error, log = self.invoke("print('BOOT FAILED')", {"required": []}, "help\n")
        self.assertIsNone(result)
        self.assertIn("before shell readiness", error)
        self.assertIn("BOOT FAILED", log)

    def test_readiness_then_input(self):
        source = "import sys; print('[shell] user mode ready'); print(sys.stdin.read())"
        result, error, log = self.invoke(source, {"required": ["help"], "timeout": 2}, "help\n")
        self.assertIsNone(error)
        self.assertEqual(result, log)
        self.assertIn("help", log)

    def test_timeout_keeps_partial_output(self):
        source = "import time; print('WAITING'); time.sleep(10)"
        result, error, log = self.invoke(source, {"required": [], "timeout": 0.2}, "help\n")
        self.assertIsNone(result)
        self.assertIn("timeout", error)
        self.assertIn("WAITING", log)

if __name__ == "__main__":
    unittest.main()
