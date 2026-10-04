"""Small, maintained T19 evidence regressions; no target logs committed."""
import unittest
import test as runner


def evidence():
    # Handwritten protocol values, independent of the acceptance implementation.
    lines = [f"USER rollback sample config={c} op={o} attempts={n}"
             for c, n in [("small", 1), ("large", 2)] for o in ["fork", "exec"]]
    lines += ["USER rollback baseline frames=10 heap=50000 tasks=1",
              "USER rollback plan repeats=2 limit=0"]
    for c, n in [("small", 1), ("large", 2)]:
        for o in ["fork", "exec"]:
            for repeat in range(2):
                for p in range(n + 1):
                    ident = f"config={c} op={o} pass={repeat} point={p}"
                    lines.append(f"USER rollback start {ident} n={n}")
                    if p < n:
                        tasks = 2 if o == "fork" else 3
                        lines.append(f"USER rollback fail {ident} attempts={p+1} fired=1 active=0 ret=-12 before_frames=20 before_heap=100000 before_tasks={tasks} frames=20 heap=100000 tasks={tasks} memory=ok fd=ok relations=ok")
                    lines.append(f"USER rollback recovery {ident} attempts={n} fired=0 active=0 memory=ok fd=ok child=73 status=74")
                    lines.append(f"USER rollback end {ident} status=74 frames=10 heap=50000 tasks=1")
    lines.append("USER rollback complete")
    return "\n".join(lines) + "\n"


class FrameRollbackTests(unittest.TestCase):
    def check(self, text):
        runner.verify("T19", text, {"required": ["USER rollback complete"], "forbidden": ["KERNEL PANIC", "[fault]"]})

    def test_valid(self):
        self.check(evidence().replace("\n", "\n[timer] tick=3\n"))

    def test_missing_duplicate_wrong_trigger_return_resource_recovery(self):
        text = evidence()
        lines = text.splitlines()
        failure = next(x for x in lines if x.startswith("USER rollback fail"))
        recovery = next(x for x in lines if x.startswith("USER rollback recovery"))
        variants = [text.replace(failure + "\n", ""), text.replace(failure, failure + "\n" + failure),
                    text.replace(failure, failure.replace("fired=1", "fired=0")),
                    text.replace(failure, failure.replace("ret=-12", "ret=-11")),
                    text.replace(failure, failure.replace(" frames=20", " frames=21")),
                    text.replace(recovery + "\n", ""), text.replace(" active=0", " active=1"),
                    text.replace("before_heap=100000", "before_heap=100001"),
                    "USER rollback complete\n" + text, text + "USER PANIC bad\n", text + "KERNEL PANIC bad\n"]
        for bad in variants:
            with self.subTest(bad=bad[:100]):
                with self.assertRaises(AssertionError):
                    self.check(bad)

    def test_cross_position_and_missing_position(self):
        text = evidence()
        lines = text.splitlines()
        rows = [i for i, x in enumerate(lines) if x.startswith("USER rollback fail config=large op=exec pass=0")]
        lines[rows[0]], lines[rows[1]] = lines[rows[1]], lines[rows[0]]
        with self.assertRaises(AssertionError):
            self.check("\n".join(lines))
        start = text.index("USER rollback start config=large op=exec pass=0 point=1")
        stop = text.index("USER rollback start config=large op=exec pass=0 point=2")
        with self.assertRaises(AssertionError):
            self.check(text[:start] + text[stop:])


if __name__ == "__main__":
    unittest.main()
