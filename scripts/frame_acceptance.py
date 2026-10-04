"""T19-only ordered evidence, scoped to the measured configurations."""
import re


def verify_frame_rollback(text):
    rows = iter(line for line in text.splitlines() if line.startswith("USER rollback"))

    def take(pattern):
        line = next(rows, "")
        match = re.fullmatch(pattern, line)
        if not match:
            raise AssertionError(f"T19: expected {pattern!r}, got {line!r}")
        return match

    counts = {}
    for config in ["small", "large"]:
        for op in ["fork", "exec"]:
            n = int(take(f"USER rollback sample config={config} op={op} attempts=([0-9]+)")[1])
            if not 1 <= n <= 256:
                raise AssertionError("T19: enumeration exceeds declared bound")
            counts[config, op] = n
    if any(counts["small", op] >= counts["large", op] for op in ["fork", "exec"]):
        raise AssertionError("T19: configurations must have distinct allocation counts")
    base = take(r"USER rollback baseline frames=([0-9]+) heap=([0-9]+) tasks=1").groups()
    repeats, limit = map(int, take(r"USER rollback plan repeats=([0-9]+) limit=([0-9]+)").groups())
    if repeats not in [1, 2] or not 0 <= limit <= 256:
        raise AssertionError("T19: invalid bounded plan")
    for config in ["small", "large"]:
        for op in ["fork", "exec"]:
            n = counts[config, op]
            points = list(range(min(n, limit) if limit else n)) + [n]
            for repeat in range(repeats):
                for point in points:
                    ident = f"config={config} op={op} pass={repeat} point={point}"
                    take(f"USER rollback start {ident} n={n}")
                    if point < n:
                        resources = take(f"USER rollback fail {ident} attempts={point+1} fired=1 active=0 ret=-12 "
                                         r"before_frames=([0-9]+) before_heap=([0-9]+) before_tasks=([0-9]+) "
                                         r"frames=([0-9]+) heap=([0-9]+) tasks=([0-9]+) memory=ok fd=ok relations=ok").groups()
                        if resources[:3] != resources[3:] or int(resources[2]) != (2 if op == "fork" else 3):
                            raise AssertionError("T19: rollback resource drift")
                    take(f"USER rollback recovery {ident} attempts={n} fired=0 active=0 memory=ok fd=ok child=73 status=74")
                    take(f"USER rollback end {ident} status=74 frames={base[0]} heap={base[1]} tasks=1")
    take("USER rollback complete")
    if next(rows, None) is not None:
        raise AssertionError("T19: extra/misplaced evidence")
