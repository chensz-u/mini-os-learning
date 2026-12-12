import unittest
from check import verify
from test_userspace import userspace_log


def allocation_log(mode="cow"):
    from test_process import process_rows
    rows = userspace_log(mode).splitlines()
    rows = rows[:rows.index("MINIOS ARCEOS process-v1 begin")]
    rows.append("MINIOS ARCEOS allocation-v1 begin")
    for kind, count in [("page", 12), ("byte", 13)]:
        rows.append(f"MINIOS ARCEOS allocation baseline kind={kind} attempts={count} pages=100 heap=1300")
        for nth in range(1, count + 1):
            rows.append(f"MINIOS ARCEOS allocation failure kind={kind} nth={nth} attempts={nth} triggered=true error=Some(NoMemory) pages=100 heap=1300 control=73")
            rows.append(f"MINIOS ARCEOS allocation retry kind={kind} nth={nth} value=73 pages=100 heap=1300")
    for nth in range(1, 8):
        rows.append(f"MINIOS ARCEOS allocation backend nth={nth} attempts={nth} triggered=true error=NoMemory retry=abcdef pages=88 heap=1234")
    for case, attempts, triggered in [("cancel", 3, "false"), ("entry-oom", 2, "true"), ("wrapper-oom", 3, "true")]:
        rows.append(f"MINIOS ARCEOS allocation capture case={case} attempts={attempts} triggered={triggered} drops=1 pages=88 heap=1234")
    from test_exec import exec_rows
    from test_cow import cow_rows
    from test_heap import heap_rows
    rows += ["MINIOS ARCEOS allocation-v1 complete pages=88 heap=1234"] + process_rows(True,mode) + exec_rows(True,mode) + cow_rows(True,mode) + heap_rows(mode) + ["MINIOS ARCEOS migration-v1 complete"]
    return "\n".join(rows) + "\n"


class AllocationEvidence(unittest.TestCase):
    def test_complete_matrix(self):
        verify(allocation_log(), 0, True)

    def test_reject_missing_trigger_rollback_retry_or_order(self):
        good = allocation_log()
        rows = good.splitlines()
        bad = [good.replace("triggered=true", "triggered=false", 1),
               good.replace("error=Some(NoMemory)", "error=None", 1),
               good.replace("error=Some(NoMemory) pages=100", "error=Some(NoMemory) pages=101", 1),
               good.replace("heap=1300 control=73", "heap=1301 control=73", 1),
               good.replace("attempts=12", "attempts=1", 1),
               good.replace("value=73", "value=0", 1),
               good.replace("complete pages=88", "complete pages=100", 1),
               good.replace("drops=1", "drops=0", 1), userspace_log()]
        for i, row in enumerate(rows):
            if "allocation failure kind=" in row or "allocation retry kind=" in row or "allocation backend nth=" in row:
                bad += ["\n".join(rows[:i] + rows[i+1:]),
                        "\n".join(rows[:i] + [row, row] + rows[i+1:])]
        i = next(i for i, row in enumerate(rows) if "failure kind=page nth=1 " in row)
        bad.append("\n".join(rows[:i] + [rows[i+1], rows[i]] + rows[i+2:]))
        for index, log in enumerate(bad):
            with self.subTest(index=index), self.assertRaises(AssertionError):
                verify(log, 0, True)

    def test_normal_build_rejects_test_controls(self):
        with self.assertRaises(AssertionError):
            verify(allocation_log(), 0)
