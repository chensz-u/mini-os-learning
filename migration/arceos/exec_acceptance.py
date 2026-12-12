"""Exec transaction evidence; each replacement belongs to its waiting parent."""
import re


def verify_exec(rows, audit, fork_mode="cow"):
    position = 0
    identities = set()

    # PIDs and injection indices are known values. Compare them literally
    # instead of compiling a different regular expression for each event.
    def take(prefix, fields=None):
        nonlocal position
        if position >= len(rows):
            raise AssertionError("missing exec evidence")
        row = rows[position]
        expected = "MINIOS ARCEOS " + prefix
        if fields is None:
            valid = row == expected
            match = None
        else:
            match = re.fullmatch(fields, row[len(expected):]) if row.startswith(expected) else None
            valid = match is not None
        if not valid:
            raise AssertionError(f"exec event {position}: {row}")
        position += 1
        return match

    resources = r"pages=([0-9]+) heap=([0-9]+)"
    fork_fields = r"child=([1-9][0-9]*) mode=" + re.escape(fork_mode)

    def task(case, injection=None):
        parent = take(f"process launch case={case} pid=", r"([1-9][0-9]*)")[1]
        child = take(f"process fork parent={parent} ", fork_fields)[1]
        group = {parent, child}
        if len(group) != 2 or identities & group:
            raise AssertionError("exec changed or reused process identities")
        identities.update(group)
        take(f"process parked parent={parent} target={child}")
        if injection:
            kind, nth = injection
            m = take(f"exec rolled-back pid={child} kind={kind} nth={nth} attempts={nth} triggered=true window=cleared error=-12 ",
                     r"root_before=(0x[0-9a-f]+) root_after=(0x[0-9a-f]+) slots=2 "
                     r"before_pages=([0-9]+) after_pages=([0-9]+) before_heap=([0-9]+) after_heap=([0-9]+)")
            if m[1] != m[2] or m[3] != m[4] or m[5] != m[6]:
                raise AssertionError("exec rollback changed root or resources")
            take(f"exec rejected pid={child} error=-12")
        elif case == "exec-invalid":
            for error in [-14, -22, -2, -22, -22]:
                take(f"exec rejected pid={child} error={error}")
        elif case == "exec-vector":
            for error in [-14, -22, -22, -14, -14, -36, -22, -22]:
                take(f"exec rejected pid={child} error={error}")
        api = 1008 if case.startswith("exec-vector") else 221
        def commit(argc, previous=None):
            m = take(f"exec committed pid={child} api={api} ",
                     rf"old_root=(0x[0-9a-f]+) new_root=(0x[0-9a-f]+) argc={argc} entry=(0x[0-9a-f]+) sp=(0x[0-9a-f]+)")
            old, new, entry, sp = (int(v, 16) for v in m.groups())
            if old == new or not old or not new or old % 4096 or new % 4096:
                raise AssertionError("exec did not replace a valid page table")
            if previous is not None and old != previous:
                raise AssertionError("exec chain lost its current address space")
            if entry != 0x10000 or not 0x7fc000 <= sp < 0x800000 or sp % 16:
                raise AssertionError("invalid exec return frame")
            return new
        previous = None
        if case == "exec-chain":
            for _ in range(8): previous = commit(2, previous)
        argc = 1 if case == "exec-fault" else (16 if case == "exec-vector-max" else 3)
        commit(argc, previous)
        status = -4 if case == "exec-fault" else 37
        if case == "exec-fault":
            take(f"user trap pid={child} cause=2 pc=0x10000 value=0xffffffff status=-4")
        else:
            grandchild = take(f"process fork parent={child} ", fork_fields)[1]
            if grandchild in identities: raise AssertionError("exec reused grandchild PID")
            identities.add(grandchild)
            take(f"process parked parent={child} target={grandchild}")
            take(f"process exit pid={grandchild} status=41")
            take(f"process waited parent={child} child={grandchild} status=41")
        take(f"process exit pid={child} status={status}")
        take(f"process waited parent={parent} child={child} status={status}")
        take(f"process exit pid={parent} status=23")
        take(f"process collected case={case} pid={parent} status=23 slots=0 blocked_observed=true")

    take("exec-v1 begin")
    task("exec-warmup")
    baseline = take("exec baseline ", resources).groups()
    for number in range(1, 9):
        take(f"exec round={number} begin")
        for case in ("exec-command", "exec-invalid", "exec-vector", "exec-vector-max", "exec-chain", "exec-fault"):
            task(case)
            if take(f"exec resources case={case} ", resources).groups() != baseline:
                raise AssertionError("exec task resources not restored")
        take(f"exec round={number} complete")
    if audit:
        # The current target ELF has eight user pages, root plus three tables,
        # and nine byte allocations (frame records plus eight shared owners). The kernel measures these.
        for kind, expected in [(1, 12), (2, 9)]:
            profile = take(f"exec profile kind={kind} attempts={expected} triggered=false ", resources)
            if profile.groups() != baseline:
                raise AssertionError("exec profiling leaked resources")
            for nth in range(1, expected + 1):
                take(f"exec injection kind={kind} nth={nth} begin")
                task("exec-oom", (kind, nth))
                values = take(f"exec injection kind={kind} nth={nth} complete ", resources).groups()
                if values != baseline:
                    raise AssertionError("exec injection resources not restored")
        for kind, nth in [(1, 1), (1, 12), (2, 1)]:
            take(f"exec vector-injection kind={kind} nth={nth} begin")
            task("exec-vector-oom", (kind, nth))
            values = take(f"exec vector-injection kind={kind} nth={nth} complete ", resources).groups()
            if values != baseline:
                raise AssertionError("exec vector injection leaked resources")
    take("exec-v1 complete")
    if position != len(rows):
        raise AssertionError("extra exec events")
