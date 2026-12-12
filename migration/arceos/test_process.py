import unittest
from process_acceptance import verify_process


def process_rows(audit=False, mode="cow"):
    rows = ["MINIOS ARCEOS process-v1 begin"]
    next_pid = 300
    def task(case, injection=None):
        nonlocal next_pid
        parent, child = next_pid, next_pid + 1
        next_pid += 2
        rows.append(f"MINIOS ARCEOS process launch case={case} pid={parent}")
        if case in ("capacity", "capacity-warmup"):
            children = list(range(child, child + 7))
            next_pid = children[-1] + 1
            for child in children: rows.append(f"MINIOS ARCEOS process fork parent={parent} child={child} mode={mode}")
            rows.extend([f"MINIOS ARCEOS process fork-rejected parent={parent} error=-11 slots=8",
                         f"MINIOS ARCEOS process wait-rejected parent={parent} target={children[-1]} error=-14",
                         f"MINIOS ARCEOS process parked parent={parent} target={children[-1]}"])
            for child in children: rows.append(f"MINIOS ARCEOS process exit pid={child} status=37")
            for child in [children[-1]] + children[:-1]:
                rows.append(f"MINIOS ARCEOS process waited parent={parent} child={child} status=37")
            rows.extend([f"MINIOS ARCEOS process exit pid={parent} status=23",
                         f"MINIOS ARCEOS process collected case={case} pid={parent} status=23 slots=0 blocked_observed=true"])
            return
        if injection:
            kind, nth = injection
            rows.append(f"MINIOS ARCEOS process fork-failed parent={parent} kind={kind} nth={nth} attempts={nth} triggered=true result=-12 slots=1 before_pages=100 after_pages=100 before_heap=2000 after_heap=2000 parent=unchanged")
        rows.append(f"MINIOS ARCEOS process fork parent={parent} child={child} mode={mode}")
        status = -4 if case == "fault-child" else 37
        if case == "orphan":
            rows.extend([f"MINIOS ARCEOS process exit pid={parent} status=23",
                         f"MINIOS ARCEOS process exit pid={child} status=37",
                         f"MINIOS ARCEOS process orphan-reaped pid={child} status=37"])
        else:
            if case == "preexited": rows.append(f"MINIOS ARCEOS process exit pid={child} status=37")
            rows.append(f"MINIOS ARCEOS process wait-rejected parent={parent} target={child} error=-14")
            if case != "preexited":
                target = 18446744073709551615 if case == "any" else child
                rows.append(f"MINIOS ARCEOS process parked parent={parent} target={target}")
            if case == "fault-child": rows.append(f"MINIOS ARCEOS user trap pid={child} cause=2 pc=0x100f4 value=0xffffffff status=-4")
            if case != "preexited": rows.append(f"MINIOS ARCEOS process exit pid={child} status={status}")
            rows.extend([f"MINIOS ARCEOS process waited parent={parent} child={child} status={status}",
                         f"MINIOS ARCEOS process exit pid={parent} status=23"])
        observed = "false" if case in ("preexited", "orphan") else "true"
        rows.append(f"MINIOS ARCEOS process collected case={case} pid={parent} status=23 slots=0 blocked_observed={observed}")
    task("warmup")
    task("capacity-warmup")
    rows.append("MINIOS ARCEOS process baseline pages=88 heap=1266")
    for number in range(1, 9):
        rows.append(f"MINIOS ARCEOS process round={number} begin")
        for case in ("specific", "capacity", "any", "fault-child", "preexited", "orphan"):
            task(case)
            rows.append(f"MINIOS ARCEOS process resources case={case} pages=88 heap=1266")
        rows.append(f"MINIOS ARCEOS process round={number} complete")
    if audit:
        for kind, count in ([(1, 12), (2, 13)] if mode == "eager" else [(1, 4), (2, 5)]):
            for nth in range(1, count + 1):
                rows.append(f"MINIOS ARCEOS process injection kind={kind} nth={nth} begin")
                task("fork-failure", (kind, nth))
                rows.append(f"MINIOS ARCEOS process injection kind={kind} nth={nth} complete pages=88 heap=1266")
    rows.append("MINIOS ARCEOS process-v1 complete")
    return rows


class ProcessEvidence(unittest.TestCase):
    def test_normal_and_audit(self):
        for audit in [False, True]: verify_process(process_rows(audit), audit)

    def test_missing_duplicated_moved_events(self):
        rows = process_rows(True)
        bad = []
        for i, row in enumerate(rows):
            if any(key in row for key in ("parked", "waited", "fork-failed", "orphan-reaped", "wait-rejected")):
                bad += [rows[:i] + rows[i+1:], rows[:i] + [row, row] + rows[i+1:]]
        first = next(i for i, row in enumerate(rows) if "process waited" in row)
        bad.append([rows[first]] + rows[:first] + rows[first+1:])
        # Preserve all lines/counts while exchanging two rounds' child results.
        results = [i for i, row in enumerate(rows) if "process waited" in row]
        moved = rows.copy()
        a, b = results[1], results[5]
        moved[a], moved[b] = moved[b], moved[a]
        bad.append(moved)
        for index, candidate in enumerate(bad):
            with self.subTest(index=index), self.assertRaises(AssertionError): verify_process(candidate, True)

    def test_false_recovery_and_exception(self):
        text = "\n".join(process_rows(True))
        for old, new in [("triggered=true", "triggered=false"), ("after_pages=100", "after_pages=101"),
                         ("after_heap=2000", "after_heap=2001"), ("slots=0", "slots=1"),
                         ("cause=2 ", "cause=20 "), ("mode=cow", "mode=eager"),
                         ("blocked_observed=true", "blocked_observed=false"), ("error=-14", "error=0"), ("status=37", "status=0")]:
            with self.subTest(old=old), self.assertRaises(AssertionError):
                verify_process(text.replace(old, new, 1).splitlines(), True)
