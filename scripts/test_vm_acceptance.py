import unittest
from vm_acceptance import verify


class VmAcceptanceTests(unittest.TestCase):
    def test_boundary_protocol_rejects_missing_trigger_undo_resources_retry(self):
        resource = "before=(20, 90000, 10, 10, 8, 6, 3, 4198400, 0) after=(20, 90000, 10, 10, 8, 6, 3, 4198400, 0)"
        lines = ["USER boundary measure phase=undo frames=4 meta=2 installed=2 undone=0 fired=0 active=0",
                 "USER boundary begin phase=undo branches=1,1",
                 "USER boundary resources phase=undo " + resource,
                 "USER boundary rollback phase=undo point=3 frames=4 meta=2 installed=1 undone=1 fired=1 active=0 branches=1,1 exact=1",
                 "USER boundary retry phase=undo data=abcdef installed=2 reused=0 exact=1 active=0"]
        for phase, point in [("meta-lazy", 0), ("meta-cow", 0), ("meta-lazy-cross", 1), ("meta-cow-cross", 1)]:
            lines.extend([f"USER boundary begin phase={phase} point={point}",
                          f"USER boundary resources phase={phase} " + resource,
                          f"USER boundary rollback phase={phase} point={point} frames={point+1} meta={point+1} installed=0 undone=0 fired=1 active=0 exact=1",
                          f"USER boundary retry phase={phase} data={'a' if point == 0 else 'abcdef'} offset=retained active=0"])
        lines.append("USER boundary exit-window cancelled=1 recovery=0")
        legacy = "\n".join([f"USER vmfail fork point={i} attempts=5 rollback=exact recovery=42" for i in range(5)] + [
            "[vmfault] vmfail cause=15 error=CowOom exit=-12", "[vmfault] vmfail cause=15 error=LazyOom exit=-12",
            "USER vmfail table point=2 attempts=3 rollback=exact offset=retained recovery=abcdef",
            "USER vmfail wait point=1 attempts=2 rollback=exact zombie=retained status=45 peer=90 recovery=47"])
        text = "\n".join(lines) + "\n" + legacy
        verify("T21", text)
        for bad in [text.replace("fired=1", "fired=0", 1), text.replace("installed=1 undone=1", "installed=0 undone=0", 1),
                    text.replace("after=(20, 90000", "after=(20, 90001", 1), text.replace(lines[4] + "\n", ""),
                    lines[1] + "\n" + text, text.replace(lines[2] + "\n" + lines[3], lines[3] + "\n" + lines[2])]:
            with self.subTest(bad=bad[:80]), self.assertRaises(AssertionError): verify("T21", bad)
    def test_combo_missing_duplicate_and_resource_drift(self):
        text = "USER vmcombo baseline frames=13 heap=53568\n" + "".join(
            f"USER vmcombo round={i} data=abcdef exit=73,44 fd=eof slots=1 frames=13 heap=53568 restored=exact\n" for i in range(8))
        verify("T22", text)
        for bad in [text.replace("round=3", "round=2"), text.replace("heap=53568 restored", "heap=53569 restored", 1), text.replace("data=abcdef", "data=abcdeg", 1)]:
            with self.assertRaises(AssertionError): verify("T22", bad)

    def test_benchmark_rejects_theoretical_or_inconsistent_metrics(self):
        text = "\n".join([
            "USER vmbench baseline pages=4 written=2 frames=13 heap=53568",
            "USER vmbench fork pages=4 written=2 bytes=0 data_delta=0 table_delta=5 mode=0",
            "USER vmbench writes pages=4 written=2 copies=2 data=12 tables=10 peak=22 mode=0",
            "USER vmbench recovered pages=4 written=2 frames=13 heap=53568 data=8 tables=5 mode=0",
            "USER vmbench complete", "[resource] vmbench frames=0 data=0 heap=0 baseline=0"])
        verify("T23", text)
        for bad in [text.replace("copies=2", "copies=0"), text.replace("bytes=0", "bytes=16384"), text.replace("data=8", "data=9"), text.replace("peak=22", "peak=13"), text.replace("USER vmbench complete", "")]:
            with self.assertRaises((AssertionError, ValueError)): verify("T23", bad)


if __name__ == "__main__": unittest.main()
