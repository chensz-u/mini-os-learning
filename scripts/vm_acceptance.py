"""Bounded, case-specific checks for the v0.5 target programs."""
import re


def rows(text, pattern):
    return [tuple(map(int, m)) for m in re.findall(pattern, text, re.M)]


def verify(case, text):
    if "USER PANIC" in text or "KERNEL PANIC" in text:
        raise AssertionError(f"{case}: unexpected panic")
    if case == "T20":
        values = rows(text, r"^USER sbrk zero-target growth=(\d+) old=(\d+) result=(-?\d+) break=(\d+)$")
        assert len(values) == 2 and [v[0] for v in values] == [0, 8192]
        assert all(v[2] == -22 and v[1] == v[3] for v in values)
        assert values[0][1] > 0 and values[1][1] == values[0][1] + 8192
        assert text.splitlines().count("USER sbrk boundaries zero-target=-22 query=ok shrink=ok below=-22 min=-22 max=-22 restored=ok") == 1
    elif case == "T21":
        verify_boundary(text)
        points = rows(text, r"^USER vmfail fork point=(\d+) attempts=(\d+) rollback=exact recovery=42$")
        assert points and [p for p, _ in points] == list(range(points[0][1])), "T21: incomplete fork failpoints"
        assert all(n == len(points) for _, n in points), "T21: inconsistent allocation count"
        assert len(re.findall(r"^\[vmfault\] vmfail cause=15 error=(?:CowOom|LazyOom) exit=-12$", text, re.M)) == 2
        for error in ["CowOom", "LazyOom"]:
            assert len(re.findall(rf"^\[vmfault\] vmfail cause=15 error={error} exit=-12$", text, re.M)) == 1
        assert "USER vmfail table point=2 attempts=3 rollback=exact offset=retained recovery=abcdef" in text
        assert "USER vmfail wait point=1 attempts=2 rollback=exact zombie=retained status=45 peer=90 recovery=47" in text
    elif case == "T22":
        baseline = rows(text, r"^USER vmcombo baseline frames=(\d+) heap=(\d+)$")
        records = rows(text, r"^USER vmcombo round=(\d+) data=abcdef exit=73,44 fd=eof slots=1 frames=(\d+) heap=(\d+) restored=exact$")
        assert len(baseline) == 1 and len(records) == 8, "T22: missing baseline/round"
        assert [r[0] for r in records] == list(range(8)), "T22: round order"
        assert all(r[1:] == baseline[0] for r in records), "T22: resource drift"
    elif case == "T23":
        b = rows(text, r"^USER vmbench baseline pages=(\d+) written=(\d+) frames=(\d+) heap=(\d+)$")
        f = rows(text, r"^USER vmbench fork pages=(\d+) written=(\d+) bytes=(\d+) data_delta=(\d+) table_delta=(\d+) mode=(\d+)$")
        w = rows(text, r"^USER vmbench writes pages=(\d+) written=(\d+) copies=(\d+) data=(\d+) tables=(\d+) peak=(\d+) mode=(\d+)$")
        r = rows(text, r"^USER vmbench recovered pages=(\d+) written=(\d+) frames=(\d+) heap=(\d+) data=(\d+) tables=(\d+) mode=(\d+)$")
        assert len(b) == len(f) == len(w) == len(r) == 1, "T23: incomplete benchmark records"
        b, f, w, r = b[0], f[0], w[0], r[0]
        assert b[:2] == f[:2] == w[:2] == r[:2] and f[-1] == w[-1] == r[-1]
        pages, written = b[:2]; mode = f[-1]
        assert pages in [4, 16] and written in [0, pages // 2, pages] and mode in [0, 1]
        assert f[4] > 0 and (f[3] == 0 if mode == 0 else f[3] >= pages)
        assert f[2] == f[3] * 4096 and w[2] == (written if mode == 0 else 0)
        assert w[5] >= b[2] + f[3] + f[4]
        assert r[2:4] == b[2:4] and r[4] + r[5] == r[2], "T23: resources not restored"
        final = rows(text, r"^\[resource\] vmbench frames=(\d+) data=0 heap=(\d+) baseline=(\d+)$")
        assert len(final) == 1 and final[0][1] == final[0][2], "T23: final heap not restored"
        resident=rows(text,r"^\[resource\] resident frames=(\d+) user=0 temporary=0 satp=0x[0-9a-f]+$" )
        if final[0][0] != 0: assert resident==[(final[0][0],)], "T23: resident Frame mismatch"
        assert text.index("USER vmbench baseline") < text.index("USER vmbench fork") < text.index("USER vmbench writes") < text.index("USER vmbench recovered") < text.index("USER vmbench complete")


def verify_boundary(text):
    events = iter(line for line in text.splitlines() if line.startswith("USER boundary ")
                  and not line.startswith("USER boundary resources phase=warm "))
    def take(pattern):
        match = re.fullmatch(pattern, next(events, ""))
        assert match, "T21: missing, duplicate or unordered boundary event"
        return match.groups()
    def resources(phase):
        before, after = take(rf"USER boundary resources phase={phase} before=(\([0-9, ]+\)) after=(\([0-9, ]+\))")
        parse = lambda value: tuple(map(int, value.strip("()").split(",")))
        before, after = parse(before), parse(after)
        assert len(before) == len(after) == 9 and before == after, "T21: boundary resource drift"
        assert before[0] == before[2] + before[3], "T21: inconsistent data/table counters"
    measured, = take(r"USER boundary measure phase=undo frames=(\d+) meta=2 installed=2 undone=0 fired=0 active=0")
    measured = int(measured); assert 4 <= measured < 16
    take(r"USER boundary begin phase=undo branches=1,1")
    resources("undo")
    take(rf"USER boundary rollback phase=undo point={measured-1} frames={measured} meta=2 installed=1 undone=1 fired=1 active=0 branches=1,1 exact=1")
    take(r"USER boundary retry phase=undo data=abcdef installed=2 reused=0 exact=1 active=0")
    for phase, point in [("meta-lazy", 0), ("meta-cow", 0), ("meta-lazy-cross", 1), ("meta-cow-cross", 1)]:
        take(rf"USER boundary begin phase={phase} point={point}")
        resources(phase)
        take(rf"USER boundary rollback phase={phase} point={point} frames={point+1} meta={point+1} installed=0 undone=0 fired=1 active=0 exact=1")
        take(rf"USER boundary retry phase={phase} data={'a' if point == 0 else 'abcdef'} offset=retained active=0")
    take(r"USER boundary exit-window cancelled=1 recovery=0")
    assert next(events, None) is None, "T21: extra boundary event"
