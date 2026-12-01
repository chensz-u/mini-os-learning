import unittest
from exec_acceptance import verify_exec


def exec_rows(audit=False, mode="cow"):
    rows = ["MINIOS ARCEOS exec-v1 begin"]
    pid = 800
    def task(case, injection=None):
        nonlocal pid
        parent, child, grandchild = pid, pid + 1, pid + 2
        pid += 3
        rows.extend([f"MINIOS ARCEOS process launch case={case} pid={parent}",
                     f"MINIOS ARCEOS process fork parent={parent} child={child} mode={mode}",
                     f"MINIOS ARCEOS process parked parent={parent} target={child}"])
        if injection:
            kind, nth = injection
            rows.append(f"MINIOS ARCEOS exec rolled-back pid={child} kind={kind} nth={nth} attempts={nth} triggered=true window=cleared error=-12 root_before=0x80700000 root_after=0x80700000 slots=2 before_pages=100 after_pages=100 before_heap=2000 after_heap=2000")
            rows.append(f"MINIOS ARCEOS exec rejected pid={child} error=-12")
        elif case == "exec-invalid":
            for error in [-14, -22, -2, -22, -22]:
                rows.append(f"MINIOS ARCEOS exec rejected pid={child} error={error}")
        elif case == "exec-vector":
            for error in [-14, -22, -22, -14, -14, -36, -22, -22]:
                rows.append(f"MINIOS ARCEOS exec rejected pid={child} error={error}")
        api = 1008 if case.startswith("exec-vector") else 221
        if case == "exec-chain":
            for index in range(8):
                old, new = (0x80700000, 0x80710000) if index % 2 == 0 else (0x80710000, 0x80700000)
                rows.append(f"MINIOS ARCEOS exec committed pid={child} api={api} old_root={old:#x} new_root={new:#x} argc=2 entry=0x10000 sp=0x7fffc0")
        argc = 1 if case == "exec-fault" else (16 if case == "exec-vector-max" else 3)
        rows.append(f"MINIOS ARCEOS exec committed pid={child} api={api} old_root=0x80700000 new_root=0x80710000 argc={argc} entry=0x10000 sp=0x7fffc0")
        if case == "exec-fault":
            rows.append(f"MINIOS ARCEOS user trap pid={child} cause=2 pc=0x10000 value=0xffffffff status=-4")
        else:
            rows.extend([f"MINIOS ARCEOS process fork parent={child} child={grandchild} mode={mode}",
                     f"MINIOS ARCEOS process parked parent={child} target={grandchild}",
                     f"MINIOS ARCEOS process exit pid={grandchild} status=41",
                     f"MINIOS ARCEOS process waited parent={child} child={grandchild} status=41"])
        status = -4 if case == "exec-fault" else 37
        rows.extend([f"MINIOS ARCEOS process exit pid={child} status={status}",
                     f"MINIOS ARCEOS process waited parent={parent} child={child} status={status}",
                     f"MINIOS ARCEOS process exit pid={parent} status=23",
                     f"MINIOS ARCEOS process collected case={case} pid={parent} status=23 slots=0 blocked_observed=true"])
    task("exec-warmup")
    rows.append("MINIOS ARCEOS exec baseline pages=88 heap=1266")
    for number in range(1, 9):
        rows.append(f"MINIOS ARCEOS exec round={number} begin")
        for case in ("exec-command", "exec-invalid", "exec-vector", "exec-vector-max", "exec-chain", "exec-fault"):
            task(case)
            rows.append(f"MINIOS ARCEOS exec resources case={case} pages=88 heap=1266")
        rows.append(f"MINIOS ARCEOS exec round={number} complete")
    if audit:
        for kind, count in [(1, 12), (2, 9)]:
            rows.append(f"MINIOS ARCEOS exec profile kind={kind} attempts={count} triggered=false pages=88 heap=1266")
            for nth in range(1, count + 1):
                rows.append(f"MINIOS ARCEOS exec injection kind={kind} nth={nth} begin")
                task("exec-oom", (kind, nth))
                rows.append(f"MINIOS ARCEOS exec injection kind={kind} nth={nth} complete pages=88 heap=1266")
        for kind, nth in [(1, 1), (1, 12), (2, 1)]:
            rows.append(f"MINIOS ARCEOS exec vector-injection kind={kind} nth={nth} begin")
            task("exec-vector-oom", (kind, nth))
            rows.append(f"MINIOS ARCEOS exec vector-injection kind={kind} nth={nth} complete pages=88 heap=1266")
    rows.append("MINIOS ARCEOS exec-v1 complete")
    return rows


class ExecEvidence(unittest.TestCase):
    def test_normal_and_audit(self):
        for audit in (False, True): verify_exec(exec_rows(audit), audit)

    def test_missing_duplicate_or_wrong_phase(self):
        rows = exec_rows(True)
        for index, row in enumerate(rows):
            if any(key in row for key in ("committed", "rolled-back", "parked", "waited", "rejected")):
                for candidate in (rows[:index] + rows[index + 1:], rows[:index] + [row, row] + rows[index + 1:]):
                    with self.subTest(index=index), self.assertRaises(AssertionError): verify_exec(candidate, True)
        positions = [i for i, row in enumerate(rows) if "exec committed" in row]
        rows[positions[1]], rows[positions[3]] = rows[positions[3]], rows[positions[1]]
        with self.assertRaises(AssertionError): verify_exec(rows, True)

    def test_false_rollback_and_frame(self):
        text = "\n".join(exec_rows(True))
        for old, new in [("triggered=true", "triggered=false"), ("window=cleared", "window=armed"),
                         ("after_pages=100", "after_pages=101"), ("after_heap=2000", "after_heap=2001"),
                         ("root_after=0x80700000", "root_after=0x80710000"),
                         ("new_root=0x80710000", "new_root=0x80700000"),
                         ("argc=3", "argc=2"), ("sp=0x7fffc0", "sp=0x7fffc1"),
                         ("api=1008", "api=221"), ("cause=2 ", "cause=20 "),
                         ("status=37", "status=0"), ("attempts=12 triggered=false", "attempts=1 triggered=false")]:
            with self.subTest(old=old), self.assertRaises(AssertionError):
                verify_exec(text.replace(old, new, 1).splitlines(), True)

    def test_no_injection_in_normal(self):
        with self.assertRaises(AssertionError): verify_exec(exec_rows(True), False)


if __name__ == "__main__":
    unittest.main()
