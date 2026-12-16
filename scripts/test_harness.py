"""Regression tests for real subprocess readiness, evidence, and timeout handling."""
import pathlib
import json
import runpy
import sys
import tempfile
import unittest
from unittest.mock import patch
import test as runner
import pipe_acceptance
import memory_shell_acceptance
from build import NORMAL_FILE_PROGRAMS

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

class PipeAcceptanceTests(unittest.TestCase):
    def test_t30_requires_fd_and_dup2_behavior(self):
        text = "USER pipe fd dup2 shared-offset standard-close eof=ok epipe=ok\n[task] pipe_fd exit=0\nRESULT T30 complete\n"
        pipe_acceptance.verify("T30", text, {})
        with self.assertRaises(AssertionError):
            pipe_acceptance.verify("T30", text.replace("shared-offset", "independent"), {})

    def test_t31_correlates_binary_count_and_real_blocking(self):
        total = 96 * 1024
        checksum = pipe_acceptance.expected_sum(total)
        writer2_checksum = pipe_acceptance.expected_sum(total // 2, total // 2)
        text = f"""USER pipe resource-baseline frames=10 heap=4096
USER pipe start writer=7 writer2=9 reader=8
[pipe] parked pid=8 operation=read
[pipe] resumed pid=8 result=512
[pipe] parked pid=7 operation=write
USER pipe peer progress=ok
[task] pipe_stress exit=42
[pipe] resumed pid=7 result=512
USER pipe writer2 bytes=49152 sum={writer2_checksum}
[task] pipe_stress exit=44
USER pipe reader bytes={total} sum={checksum}
USER pipe resources frames=10 heap=4096 restored=ok
USER pipe stream bytes={total} sum={checksum} verified=binary-fifo
[task] pipe_stress exit=0
[task] pipe_stress exit=0
USER pipe competition start writer0=12 writer1=13
[pipe] parked pid=12 operation=write
[pipe] parked pid=13 operation=write
USER pipe competition waiting writer0=12 writer1=13 capacity=full
[pipe] resumed pid=12 result=512
[pipe] resumed pid=13 result=512
USER pipe competition writer0 pid=12 bytes=16384 sum={pipe_acceptance.expected_competition_sum(writer=0)}
[task] pipe_stress exit=60
USER pipe competition writer1 pid=13 bytes=16384 sum={pipe_acceptance.expected_competition_sum(writer=1)}
[task] pipe_stress exit=61
USER pipe competition stream bytes=32768 writer0=16384 writer1=16384 sum0={pipe_acceptance.expected_competition_sum(writer=0)} sum1={pipe_acceptance.expected_competition_sum(writer=1)} ordered=ok
RESULT T31 complete
"""
        pipe_acceptance.verify("T31", text, {})
        variants = [
            text.replace(f"sum={checksum} verified", "sum=1 verified"),
            text.replace("[pipe] parked pid=7 operation=write\n", ""),
            text.replace("[task] pipe_stress exit=42\n", "").replace("[pipe] resumed pid=7 result=512\n", "[pipe] resumed pid=7 result=512\n[task] pipe_stress exit=42\n"),
            text.replace("USER pipe reader bytes=98304", "USER pipe reader bytes=98303"),
            text.replace("USER pipe resource-baseline frames=10 heap=4096", "USER pipe resource-baseline frames=10 heap=4097"),
            text.replace(f"sum={writer2_checksum}", "sum=0"),
            text.replace("[pipe] parked pid=13 operation=write\n", ""),
            text.replace("writer1=13 capacity=full", "writer1=12 capacity=full"),
            text.replace("USER pipe competition stream bytes=32768", "USER pipe competition stream bytes=32767"),
            text.replace("sum1=", "sum1=0"),
        ]
        for bad in variants:
            with self.assertRaises(AssertionError):
                pipe_acceptance.verify("T31", bad, {})

    def test_t32_requires_lifecycle_exec_fault_and_equal_resources(self):
        text = self.t32_fixture()
        pipe_acceptance.verify("T32", text, {})
        variants = [
            text.replace("endpoint=last-writer", "endpoint=other", 1),
            text.replace("[pipe] resumed pid=1011 result=-32", "[pipe] resumed pid=1011 result=0", 1),
            text.replace("USER pipe lifecycle event round=100 kind=exec-failure", "USER pipe lifecycle event round=99 kind=exec-failure", 1),
            text.replace("tasks=1 pipes=0 frames=10 heap=4096 restored=ok", "tasks=1 pipes=1 frames=10 heap=4096 restored=ok", 1),
            text.replace("[task] fault exit=-11\n", "", 1),
            text.replace("[pipe] parked pid=1010 operation=read\n", "", 1),
        ]
        for bad in variants:
            with self.assertRaises(AssertionError):
                pipe_acceptance.verify("T32", bad, {})

    def test_t32_rejects_dup2_without_blocked_wakeup(self):
        text = self.t32_fixture()
        chain = [
            "[pipe] parked pid=1014 operation=write",
            "USER pipe close-wake waiting round=1 kind=dup2 pid=1014",
            "USER pipe close-wake close round=1 kind=dup2 pid=1014 endpoint=last-reader action=dup2 source=3 target=5",
            "[pipe] resumed pid=1014 result=-32",
            "USER pipe close-wake resumed round=1 kind=dup2 pid=1014 result=-32",
            "[task] pipe_lifecycle exit=57",
        ]
        missing_chain = text
        for line in chain:
            missing_chain = missing_chain.replace(line + "\n", "", 1)
        variants = [
            missing_chain,
            text.replace(chain[1] + "\n", "", 1),
            text.replace("action=dup2 source=3 target=5", "action=close source=3 target=5", 1),
            text.replace(chain[3], "[pipe] resumed pid=1014 result=0", 1),
            text.replace(chain[4], "USER pipe close-wake resumed round=1 kind=dup2 pid=9999 result=-32", 1),
            text.replace(chain[2] + "\n" + chain[3], chain[3] + "\n" + chain[2], 1),
            text.replace(chain[1], chain[1] + "\n" + chain[1], 1),
        ]
        for bad in variants:
            with self.assertRaises(AssertionError):
                pipe_acceptance.verify("T32", bad, {})

    def t32_fixture(self):
        lines = [
            "USER pipe lifecycle baseline frames=10 heap=4096",
            "USER pipe lifecycle rounds=100",
        ]
        for round_number in range(1, 101):
            reader = 1000 + round_number * 10
            writer = reader + 1
            fault_reader = reader + 2
            owner = reader + 3
            replacement = reader + 4
            lines.extend([
                f"USER pipe lifecycle round={round_number} begin",
                f"USER pipe lifecycle event round={round_number} kind=exec-success pid={reader} status=41",
                "[task] pipe_exec_check exit=41",
                f"USER pipe lifecycle event round={round_number} kind=exec-failure pid={writer} status=43 errno=-2 fd=retained",
                f"USER pipe lifecycle event round={round_number} kind=dup2-retained pid={fault_reader} byte=100 status=56",
                f"[pipe] parked pid={replacement} operation=write",
                f"USER pipe close-wake waiting round={round_number} kind=dup2 pid={replacement}",
                f"USER pipe close-wake close round={round_number} kind=dup2 pid={replacement} endpoint=last-reader action=dup2 source=3 target=5",
                f"[pipe] resumed pid={replacement} result=-32",
                f"USER pipe close-wake resumed round={round_number} kind=dup2 pid={replacement} result=-32",
                "[task] pipe_lifecycle exit=57",
                f"USER pipe lifecycle event round={round_number} kind=dup2-replacement pid={replacement} epipe=-32 byte=114 reused=3/4 status=57",
                f"USER pipe lifecycle event round={round_number} kind=buffered-eof pid={owner} bytes=abc status=0",
                f"USER pipe lifecycle event round={round_number} kind=closed-reader-epipe pid={reader} result=-32 status=0",
                f"[pipe] parked pid={reader} operation=read",
                f"USER pipe close-wake waiting round={round_number} kind=reader pid={reader}",
                f"USER pipe close-wake close round={round_number} kind=reader pid={reader} endpoint=last-writer",
                f"[pipe] resumed pid={reader} result=0",
                f"USER pipe close-wake resumed round={round_number} kind=reader pid={reader} result=0",
                f"USER pipe lifecycle event round={round_number} kind=reader-close-eof pid={reader} result=0 status=0",
                f"[pipe] parked pid={writer} operation=write",
                f"USER pipe close-wake waiting round={round_number} kind=writer pid={writer}",
                f"USER pipe close-wake close round={round_number} kind=writer pid={writer} endpoint=last-reader",
                f"[pipe] resumed pid={writer} result=-32",
                f"USER pipe close-wake resumed round={round_number} kind=writer pid={writer} result=-32",
                f"USER pipe lifecycle event round={round_number} kind=writer-close-epipe pid={writer} result=-32 status=55",
                f"[pipe] parked pid={fault_reader} operation=read",
                f"USER pipe close-wake waiting round={round_number} kind=fault-owner pid={fault_reader}",
                f"USER pipe close-wake owner-start round={round_number} reader={fault_reader} owner={owner}",
                "[task] fault exit=-11",
                f"[pipe] resumed pid={fault_reader} result=0",
                f"USER pipe close-wake resumed round={round_number} kind=fault-owner pid={fault_reader} result=0",
                f"USER pipe lifecycle event round={round_number} kind=fault-owner-eof reader={fault_reader} owner={owner} result=0 reader-status=0 owner-status=-11",
                f"USER pipe lifecycle round={round_number} tasks=1 pipes=0 frames=10 heap=4096 restored=ok",
            ])
        lines.extend([
            "USER pipe lifecycle complete rounds=100 frames=10 heap=4096",
            "RESULT T32 complete",
        ])
        return "\n".join(lines) + "\n"

    def test_t32_rejects_one_time_lifecycle_summary_without_close_wake_rounds(self):
        text = """USER pipe lifecycle baseline frames=10 heap=4096
USER pipe exec fd=3 bytes=exec
[task] pipe_exec_check exit=41
[task] fault exit=-11
USER pipe lifecycle rounds=100 eof=buffered epipe=closed dup=independent exec=retained fault=closed resources=exact-per-round frames=10 heap=4096
RESULT T32 complete
"""
        with self.assertRaises(AssertionError):
            pipe_acceptance.verify("T32", text, {})

    def test_t33_requires_failpoint_rollback_retry_and_partial_launch_cleanup(self):
        parked = "".join(f"[pipe] parked pid={pid} operation=read\n" for pid in range(1, 7))
        text = """USER pipe cross-page baseline frames=10 heap=4096 data=3 tables=4 leaves=7
USER pipe cross-page rollback frames=10 heap=4096 data=3 tables=4 leaves=7 attempts=4 fired=1 install=1 undo=1 active=0
USER pipe wrapped read=-12 fired=1 retry=0123456789abcdef
USER pipe cross-page retry repeated=no-growth data=3 tables=6 leaves=7 retained-empty-tables=2 shrink=ok
USER pipe publish-failure injected=1 released=ok retry=ok active=0
USER pipe startup-gate begin blockers=6
""" + parked + """USER pipe startup-gate all-waiting=6
[shell] fork stage 1 failed=-11 (EAGAIN)
[task] pipe_failure exit=125
USER pipe startup-gate partial-fork=EAGAIN children=1 started=0 blockers=6 reaped=ok gates=0 resources=restored
""" + "[task] pipe_failure exit=0\n" * 9 + """USER pipe failure baseline frames=12 heap=12288
USER pipe failure paths=fd-capacity,cow,cross-page,ENOMEM,pool,startup-gate resources=restored frames=12 heap=12288
RESULT T33 complete
"""
        pipe_acceptance.verify("T33", text, {})
        variants = [
            text.replace("attempts=4 fired=1", "attempts=4 fired=0"),
            text.replace("wrapped read=-12", "wrapped read=16"),
            text.replace("install=1 undo=1", "install=1 undo=0"),
            text.replace("retry=ok", "retry=missing", 1),
            text.replace("rollback frames=10 heap=4096", "rollback frames=11 heap=4096"),
            text.replace("resources=restored frames=12 heap=12288", "resources=restored frames=13 heap=12288"),
            text.replace("[shell] fork stage 1 failed=-11 (EAGAIN)\n", ""),
        ]
        for bad in variants:
            with self.assertRaises(AssertionError):
                pipe_acceptance.verify("T33", bad, {})

    def test_t34_requires_exact_raw_output_and_restart_persistence(self):
        first = """RESULT T34 session-complete
USER shell argv argc=3 arg0=argvcheck arg1=alpha arg2=beta
[task] argvcheck exit=0
[shell] stage=0 child=11 exit=0
USER shell argv quoted=ok empty=utf8 operators=literal backslash=literal
[task] argvcheck exit=0
[shell] stage=0 child=12 exit=0
bytes=6 lines=0
[task] cat exit=0
[shell] stage=0 child=13 exit=0
abcXYZ[task] cat exit=0
[shell] stage=0 child=14 exit=0
AabcXYZ[task] cat exit=0
[shell] stage=0 child=15 exit=0
a|b > c[task] cat exit=0
[shell] stage=0 child=16 exit=0
你好[task] cat exit=0
[shell] stage=0 child=17 exit=0
[shell] syntax error: OutputNotLast
[shell] exec failed=-2 (ENOENT)
cat: open failed=-2
sum: invalid integer
help history shutdown
bytes=102400 lines=0
mini-os> cat review-big9.txt | wc | definitely-missing
wc: output failed=-32
[task] wc exit=1
[shell] stage=1 child=21 exit=1
[shell] stage=2 child=22 exit=127
mini-os>
"""
        second = """RESULT T34 session-complete
bytes=6 lines=0
[task] cat exit=0
[shell] stage=0 child=18 exit=0
AabcXYZ[task] cat exit=0
[shell] stage=0 child=19 exit=0
original[task] cat exit=0
[shell] stage=0 child=20 exit=0
"""
        pipe_acceptance.verify("T34", first, {"phase": "write-and-shell"})
        pipe_acceptance.verify("T34", second, {"phase": "read-after-restart"})
        for text, phase in [(first, "write-and-shell"), (second, "read-after-restart")]:
            with self.subTest(phase=phase), self.assertRaisesRegex(AssertionError, "timer"):
                pipe_acceptance.verify("T34", text + "[timer] tick=3\n", {"phase": phase})
        with self.assertRaises(AssertionError):
            pipe_acceptance.verify("T34", second.replace("AabcXYZ", "AabcXY"), {"phase": "read-after-restart"})
        for bad in [
            first.replace("wc: output failed=-32\n", "", 1),
            first.replace("[task] wc exit=1", "[task] wc exit=0", 1),
            first.replace("[shell] stage=1 child=21 exit=1", "[shell] stage=1 child=21 exit=0", 1),
            first.replace("[shell] stage=2 child=22 exit=127", "[shell] stage=2 child=22 exit=0", 1),
            first.replace("bytes=102400 lines=0", "bytes=102399 lines=0", 1),
        ]:
            with self.assertRaises(AssertionError):
                pipe_acceptance.verify("T34", bad, {"phase": "write-and-shell"})

    def test_t35_requires_success_and_distinct_output_error_results(self):
        text = """USER wc probe begin case=success pid=20 expected_status=0 expected_errno=0
bytes=7 lines=1
[task] wc exit=0
USER wc probe end case=success pid=20 status=0 expected_status=0 expected_errno=0
USER wc probe begin case=closed pid=21 expected_status=1 expected_errno=-9
wc: output failed=-9
[task] wc exit=1
USER wc probe end case=closed pid=21 status=1 expected_status=1 expected_errno=-9
USER wc probe begin case=wrong-direction pid=22 expected_status=1 expected_errno=-9
wc: output failed=-9
[task] wc exit=1
USER wc probe end case=wrong-direction pid=22 status=1 expected_status=1 expected_errno=-9
USER wc probe begin case=epipe pid=23 expected_status=1 expected_errno=-32
wc: output failed=-32
[task] wc exit=1
USER wc probe end case=epipe pid=23 status=1 expected_status=1 expected_errno=-32
USER wc probe begin case=enospc pid=24 expected_status=1 expected_errno=-28
wc: output failed=-28
[task] wc exit=1
USER wc probe end case=enospc pid=24 status=1 expected_status=1 expected_errno=-28
USER wc probe results success=0 closed=1 wrong-direction=1 epipe=1 enospc=1
RESULT T35 complete
"""
        pipe_acceptance.verify("T35", text, {})
        variants = [
            text.replace("wc: output failed=-9\n", "", 1),
            text.replace("wc: output failed=-32", "wc: output failed=-9", 1),
            text.replace("USER wc probe end case=epipe pid=23 status=1", "USER wc probe end case=epipe pid=99 status=1", 1),
            text.replace("[task] wc exit=1", "[task] wc exit=0", 1),
            text.replace("USER wc probe begin case=wrong-direction", "USER wc probe begin case=closed", 1),
            text.replace("enospc=1", "enospc=0", 1),
        ]
        for bad in variants:
            with self.assertRaises(AssertionError):
                pipe_acceptance.verify("T35", bad, {})

class MemoryShellAcceptanceTests(unittest.TestCase):
    def fixture(self):
        return """mini-os> cowdemo
[task] cowdemo exit=31
cowdemo parent: page0=41 page1=52 reserved=3 resident=3 fork_bytes=0 copies=3
USER cowdemo isolation=both-directions exit=31 released=3
[task] cowdemo exit=0
[shell] stage=0 child=41 exit=0
mini-os> heapdemo
[task] heapdemo exit=32
USER heapdemo lazy=4 zero=4 isolated=1 shrink=4 regrow-zero=4 bounds=4
[task] heapdemo exit=0
[shell] stage=0 child=42 exit=0
mini-os> vmstat
vmstat v1: physical=38 data=17 tables=21 peak=50
events: global_copies=8 unique_reuses=5 lazy=11 process_copies=0 process_lazy=0 mode=0
[task] vmstat exit=0
[shell] stage=0 child=43 exit=0
mini-os> shutdown
RESULT shell session-complete
"""

    def test_exact_manifest_and_three_command_exit_chains(self):
        memory_shell_acceptance.verify(self.fixture(), NORMAL_FILE_PROGRAMS)
        for bad_names in [
            list(NORMAL_FILE_PROGRAMS[:-1]),
            list(NORMAL_FILE_PROGRAMS) + ["wc_failure"],
            [name for name in NORMAL_FILE_PROGRAMS if name != "wc"],
        ]:
            with self.assertRaises(AssertionError):
                memory_shell_acceptance.verify(self.fixture(), bad_names)

    def test_normal_shell_rejects_timer_diagnostics_including_echo(self):
        text = self.fixture()
        for replacement in (
            "[timer] tick=2\nmini-os> vmstat",
            "mini-os> [timer] tick=2\nvmstat",
            "mini-os> vmsta[timer] tick=2\nt",
        ):
            with self.subTest(replacement=replacement), self.assertRaisesRegex(
                AssertionError, "timer"
            ):
                memory_shell_acceptance.verify(
                    text.replace("mini-os> vmstat", replacement), NORMAL_FILE_PROGRAMS
                )

    def test_rejects_missing_or_nonzero_task_and_stage_exits(self):
        text = self.fixture()
        variants = [
            text.replace("[shell] stage=0 child=41 exit=0", "[shell] child exit=0"),
            text.replace("[task] heapdemo exit=0", "[task] heapdemo exit=1"),
            text.replace("[shell] stage=0 child=43 exit=0", "[shell] stage=0 child=43 exit=1"),
            text.replace("mode=0", "mode=1"),
            text.replace("fork_bytes=0", "fork_bytes=1"),
            text.replace("process_copies=0", "process_copies=1"),
            text.replace("mini-os> shutdown", "[pipe] parked pid=99 operation=read\nmini-os> shutdown"),
            text.replace("USER cowdemo isolation=both-directions exit=31 released=3\n", ""),
        ]
        for bad in variants:
            with self.assertRaises(AssertionError):
                memory_shell_acceptance.verify(bad, NORMAL_FILE_PROGRAMS)


class DirectoryShellContractTests(unittest.TestCase):
    def test_t12_help_expectation_matches_normal_shell_commands(self):
        source = (runner.ROOT / "user/src/bin/shell.rs").read_text()
        line = next(line for line in source.splitlines() if 'println!("help history' in line)
        help_text = line.split('println!("', 1)[1].split('");', 1)[0]
        rules = json.loads((runner.ROOT / "tests/cases.json").read_text())["T12"]
        self.assertEqual(rules["ordered"][1], help_text)

class LaunchConfigurationTests(unittest.TestCase):
    def launch(self, metadata=True, damage=None):
        with tempfile.TemporaryDirectory() as folder:
            root = pathlib.Path(folder)
            build = root / "build"
            build.mkdir()
            elf, binary = build / "kernel.elf", build / "kernel.bin"
            elf.write_bytes(b"test eager ELF")
            binary.write_bytes(b"test eager loader")
            manifest = {"version": 1, "case": "T19",
                        "kernel_sha256": runner.sha256_file(elf),
                        "binary_sha256": runner.sha256_file(binary),
                        "config": {"fork_mode": "eager", "mini_os_rounds": "17",
                                   "mini_os_fd_rounds": "3", "mini_os_frame_limit": "4",
                                   "mini_os_frame_repeats": "1", "pipe_capacity_bytes": 1024}}
            if metadata:
                (build / "kernel.build.json").write_text(json.dumps(manifest))
            if damage == "elf":
                elf.write_bytes(b"different ELF")
            if damage == "binary":
                binary.write_bytes(b"different loader")
            if damage == "json":
                (build / "kernel.build.json").write_text("{bad")
            command = [sys.executable, "-c", "print('BOOT OK')",
                       f"loader,file={binary},addr=0x80200000"]
            with patch.object(runner, "ROOT", root), patch.object(runner, "command", return_value=command), \
                    patch.dict(runner.os.environ, {"FORK_MODE": "cow", "MINI_OS_ROUNDS": "999"}):
                runner.boot("regression", {"required": ["BOOT OK"]})
            record = json.loads((root / "tests/logs/regression.run.json").read_text())
            attempts = list((root / "tests/logs/attempts").rglob("*.run.json"))
            self.assertEqual(len(attempts), 1)
            self.assertEqual(json.loads(attempts[0].read_text()), record)
            return record

    def test_launch_uses_built_configuration_not_parent_environment(self):
        record = self.launch()
        self.assertEqual(record["config"]["fork_mode"], "eager")
        self.assertEqual(record["config"]["mini_os_rounds"], "17")
        self.assertEqual(record["build_provenance"]["status"], "verified")
        self.assertEqual(record["build_provenance"]["case"], "T19")

    def test_historical_kernel_without_manifest_is_unknown(self):
        record = self.launch(metadata=False)
        self.assertIsNone(record["config"]["fork_mode"])
        self.assertIsNone(record["config"]["pipe_capacity_bytes"])
        self.assertEqual(record["build_provenance"]["status"], "unknown")

    def test_stale_or_corrupt_manifest_never_labels_kernel(self):
        for damage in ["elf", "binary", "json"]:
            with self.subTest(damage=damage):
                record = self.launch(damage=damage)
                self.assertIsNone(record["config"]["fork_mode"])
                self.assertEqual(record["build_provenance"]["status"], "invalid")


class LaunchElfSnapshotTests(unittest.TestCase):
    def exercise(self, mutation, fail=False, timeout=False, loader=True):
        with tempfile.TemporaryDirectory() as folder:
            root = pathlib.Path(folder)
            build = root / "build"
            build.mkdir()
            elf = build / "kernel.elf"
            original = b"original launch ELF"
            elf.write_bytes(original)
            (build / "kernel.bin").write_bytes(b"loader")
            logs = root / "tests/logs"
            logs.mkdir(parents=True)
            (logs / "regression.kernel.elf").write_bytes(b"stale previous ELF")
            source = ("import pathlib,sys,time; p=pathlib.Path(sys.argv[1]); " + mutation
                      + "; print('BOOT OK',flush=True); "
                      + ("time.sleep(10)" if timeout else "sys.exit(7)" if fail else "sys.exit(0)"))
            cmd = [sys.executable, "-u", "-c", source, str(elf)]
            if loader:
                cmd.append(f"loader,file={build / 'kernel.bin'},addr=0x80200000")
            with patch.object(runner, "ROOT", root), patch.object(runner, "command", return_value=cmd):
                if fail or timeout:
                    with self.assertRaisesRegex(AssertionError, "timeout" if timeout else "QEMU exit 7"):
                        runner.boot("regression", {"required": ["BOOT OK"], "timeout": 0.3 if timeout else 3})
                else:
                    runner.boot("regression", {"required": ["BOOT OK"]})
            record = json.loads((logs / "regression.run.json").read_text())
            attempts = list((logs / "attempts").rglob("*.run.json"))
            self.assertEqual(len(attempts), 1)
            self.assertEqual(json.loads(attempts[0].read_text()), record)
            archived = attempts[0].with_name("regression.kernel.elf")
            if loader:
                self.assertEqual((logs / "regression.kernel.elf").read_bytes(), original)
                self.assertEqual(archived.read_bytes(), original)
                self.assertEqual(runner.sha256_file(archived), record["kernel_sha256"])
            else:
                self.assertIsNone(record["kernel_sha256"])
                self.assertFalse(archived.exists())

    def test_running_process_replacement_keeps_launch_elf(self):
        self.exercise("p.write_bytes(b'replaced during run')")

    def test_failed_process_deletion_keeps_launch_elf_and_failure_record(self):
        self.exercise("p.unlink()", fail=True)

    def test_timeout_deletion_keeps_launch_elf_and_timeout_record(self):
        self.exercise("p.unlink()", timeout=True)

    def test_no_loader_does_not_archive_stale_elf(self):
        self.exercise("pass", loader=False)

    def test_protection_probe_uses_launch_archive_after_replacement(self):
        import kernel_acceptance
        with tempfile.TemporaryDirectory() as folder:
            root = pathlib.Path(folder)
            build = root / "build"
            build.mkdir()
            elf = build / "kernel.elf"
            original = b"original probe ELF"
            elf.write_bytes(original)
            (build / "kernel.bin").write_bytes(b"loader")
            cmd = [sys.executable, "-c",
                   "import pathlib,sys; pathlib.Path(sys.argv[1]).write_bytes(b'replaced'); print('PROBE')",
                   str(elf), f"loader,file={build / 'kernel.bin'},addr=0x80200000"]

            def check_probe(case, text, archived):
                self.assertEqual(case, "T24")
                self.assertEqual(text.strip(), "PROBE")
                self.assertNotEqual(archived, elf)
                self.assertEqual(archived.read_bytes(), original)
                self.assertEqual(elf.read_bytes(), b"replaced")

            with patch.object(runner, "ROOT", root), patch.object(runner, "command", return_value=cmd), \
                    patch.object(runner, "verify"), \
                    patch.object(kernel_acceptance, "verify_probe_elf", side_effect=check_probe) as probe:
                runner.boot("T24", {"required": ["PROBE"]})
            probe.assert_called_once()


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
        for case in ["T15", "T16", "T18", "T19", "T20", "T21", "T22", "T29",
                     "T30", "T31", "T32", "T33", "T34", "T35", "T36", "T37", "T38", "T39", "T40", "T41"]:
            with self.subTest(case=case), patch.object(sys, "argv", ["run.py", case]), \
                    patch("subprocess.run") as launch:
                with self.assertRaises(SystemExit) as stopped:
                    runpy.run_path(str(runner.ROOT / "scripts/run.py"), run_name="__main__")
                self.assertIn(f"make test CASE={case}", str(stopped.exception))
                launch.assert_not_called()

    def test_fd_probe_rejects_debug_before_launch(self):
        for case in ["T18", "T19", "T20", "T21", "T22", "T29",
                     "T30", "T31", "T32", "T33", "T34", "T35", "T36", "T37", "T38", "T39", "T40", "T41"]:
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
