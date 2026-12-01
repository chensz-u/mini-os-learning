"""Ordered evidence for COW/eager fork, blocking wait, and orphan collection."""
import re


def verify_process(rows, audit, fork_mode="cow"):
    position = 0
    pids = set()
    def take(pattern):
        nonlocal position
        if position >= len(rows): raise AssertionError("missing process evidence")
        match = re.fullmatch("MINIOS ARCEOS " + pattern, rows[position])
        if not match: raise AssertionError(f"process event {position}: {rows[position]}")
        position += 1
        return match

    def task(case, injection=None):
        parent = int(take(rf"process launch case={case} pid=([1-9][0-9]*)")[1])
        if case in ("capacity", "capacity-warmup"):
            children = [int(take(rf"process fork parent={parent} child=([1-9][0-9]*) mode={fork_mode}")[1]) for _ in range(7)]
            identities = {parent, *children}
            if len(identities) != 8 or identities & pids: raise AssertionError("capacity identity mismatch")
            pids.update(identities)
            take(rf"process fork-rejected parent={parent} error=-11 slots=8")
            take(rf"process wait-rejected parent={parent} target={children[-1]} error=-14")
            take(rf"process parked parent={parent} target={children[-1]}")
            exited, waited = set(), set()
            parked = True
            while len(waited) < 7:
                row = take(r"process (.*)")[1]
                event = re.fullmatch(r"exit pid=([0-9]+) status=37", row)
                if event:
                    child = int(event[1])
                    if child not in children or child in exited: raise AssertionError("wrong/duplicate child exit")
                    exited.add(child)
                    continue
                event = re.fullmatch(rf"waited parent={parent} child=([0-9]+) status=37", row)
                if event:
                    child = int(event[1])
                    if child not in exited or child in waited or (not waited and child != children[-1]):
                        raise AssertionError("wait consumed the wrong child")
                    waited.add(child)
                    parked = False
                    continue
                if row == f"parked parent={parent} target=18446744073709551615" and not parked:
                    parked = True
                    continue
                raise AssertionError("unexpected capacity event: " + row)
            take(rf"process exit pid={parent} status=23")
            take(rf"process collected case={case} pid={parent} status=23 slots=0 blocked_observed=true")
            return
        if injection:
            kind, nth = injection
            m = take(rf"process fork-failed parent={parent} kind={kind} nth={nth} attempts={nth} triggered=true result=-12 slots=1 before_pages=([0-9]+) after_pages=([0-9]+) before_heap=([0-9]+) after_heap=([0-9]+) parent=unchanged")
            if m[1] != m[2] or m[3] != m[4]: raise AssertionError("fork failure leaked resources")
        child = int(take(rf"process fork parent={parent} child=([1-9][0-9]*) mode={fork_mode}")[1])
        if parent == child or parent in pids or child in pids: raise AssertionError("invalid process identity")
        pids.update((parent, child))
        status = -4 if case == "fault-child" else 37
        if case == "orphan":
            take(rf"process exit pid={parent} status=23")
            take(rf"process exit pid={child} status=37")
            take(rf"process orphan-reaped pid={child} status=37")
        else:
            if case == "preexited": take(rf"process exit pid={child} status=37")
            take(rf"process wait-rejected parent={parent} target={child} error=-14")
            target = 2**64 - 1 if case == "any" else child
            parked = f"MINIOS ARCEOS process parked parent={parent} target={target}"
            if case != "preexited" or (position < len(rows) and rows[position] == parked):
                take(rf"process parked parent={parent} target={target}")
            if case == "fault-child":
                trap = take(rf"user trap pid={child} cause=2 pc=(0x[0-9a-f]+) value=(0x[0-9a-f]+) status=-4")
                if not 0x10000 <= int(trap[1], 16) < 0x11000: raise AssertionError("bad child trap PC")
            if case != "preexited": take(rf"process exit pid={child} status={status}")
            take(rf"process waited parent={parent} child={child} status={status}")
            take(rf"process exit pid={parent} status=23")
        observed = "false" if case in ("preexited", "orphan") else "true"
        take(rf"process collected case={case} pid={parent} status=23 slots=0 blocked_observed={observed}")

    take("process-v1 begin")
    task("warmup")
    task("capacity-warmup")
    baseline = take(r"process baseline pages=([0-9]+) heap=([0-9]+)").groups()
    for number in range(1, 9):
        take(rf"process round={number} begin")
        for case in ("specific", "capacity", "any", "fault-child", "preexited", "orphan"):
            task(case)
            if take(rf"process resources case={case} pages=([0-9]+) heap=([0-9]+)").groups() != baseline:
                raise AssertionError("process resources did not recover")
        take(rf"process round={number} complete")
    if audit:
        for kind, count in ([(1, 12), (2, 13)] if fork_mode == "eager" else [(1, 4), (2, 5)]):
            for nth in range(1, count + 1):
                take(rf"process injection kind={kind} nth={nth} begin")
                task("fork-failure", (kind, nth))
                if take(rf"process injection kind={kind} nth={nth} complete pages=([0-9]+) heap=([0-9]+)").groups() != baseline:
                    raise AssertionError("fork failure retry did not recover")
    take("process-v1 complete")
    if position != len(rows): raise AssertionError("extra process events")
