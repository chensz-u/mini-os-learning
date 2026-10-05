"""Strict contract for the ordinary COW Shell memory-program smoke run."""
import re

from build import NORMAL_FILE_PROGRAMS


def verify_manifest(names):
    if list(names) != list(NORMAL_FILE_PROGRAMS):
        raise AssertionError(
            "normal Shell app manifest differs from the exact supported program set"
        )


def verify(text, names):
    verify_manifest(names)
    text = text.replace("\r\n", "\n")
    if "[timer] tick=" in text:
        raise AssertionError("normal Shell emitted verbose timer diagnostics")
    for marker in ("USER PANIC", "KERNEL PANIC", "[fault]", "[vmfault]"):
        if marker in text:
            raise AssertionError(f"normal Shell run contains forbidden marker {marker!r}")
    if any(line.startswith(("[pipe] parked ", "[pipe] resumed ")) for line in text.splitlines()):
        raise AssertionError("normal Shell emitted verbose pipe wait traces")

    lines = text.splitlines()
    pids = []
    for program in ("cowdemo", "heapdemo", "vmstat"):
        prompts = [index for index, line in enumerate(lines) if line == f"mini-os> {program}"]
        if len(prompts) != 1:
            raise AssertionError(f"{program}: expected one command prompt")
        start = prompts[0]
        end = next(
            (index for index in range(start + 1, len(lines))
             if lines[index].startswith("mini-os> ") or lines[index] == "RESULT shell session-complete"),
            len(lines),
        )
        block = lines[start + 1:end]
        if program == "cowdemo":
            required = "USER cowdemo isolation=both-directions exit=31 released=3"
            inner_exit = "[task] cowdemo exit=31"
            outer_exit = "[task] cowdemo exit=0"
        elif program == "heapdemo":
            required = "USER heapdemo lazy=4 zero=4 isolated=1 shrink=4 regrow-zero=4 bounds=4"
            inner_exit = "[task] heapdemo exit=32"
            outer_exit = "[task] heapdemo exit=0"
        else:
            required = None
            inner_exit = None
            outer_exit = "[task] vmstat exit=0"

        if required is not None:
            for marker in (required, inner_exit, outer_exit):
                if block.count(marker) != 1:
                    raise AssertionError(f"{program}: missing/duplicate evidence {marker!r}")
            if program == "cowdemo" and sum(
                line.startswith("cowdemo parent: ") and "fork_bytes=0" in line for line in block
            ) != 1:
                raise AssertionError("cowdemo: parent copy metric missing")
        else:
            if sum(line.startswith("vmstat v1:") for line in block) != 1:
                raise AssertionError("vmstat: output header missing/duplicated")
            if not any(re.search(r"\bmode=0\b", line) for line in block):
                raise AssertionError("vmstat: default COW mode not shown")
            if not any(re.search(r"\bprocess_copies=0\b", line) for line in block):
                raise AssertionError("vmstat: expected process copy metric missing")
            if block.count(outer_exit) != 1:
                raise AssertionError("vmstat: task exit missing/duplicated")

        stages = [
            re.fullmatch(r"\[shell\] stage=0 child=([1-9][0-9]*) exit=0", line)
            for line in block
        ]
        stages = [match for match in stages if match]
        if len(stages) != 1:
            raise AssertionError(f"{program}: missing/duplicate successful Shell stage exit")
        pids.append(stages[0].group(1))
        if program in ("cowdemo", "heapdemo"):
            if not (block.index(inner_exit) < block.index(required) < block.index(outer_exit)
                    < block.index(stages[0].group(0))):
                raise AssertionError(f"{program}: child result and Shell stage exits are out of order")
        elif not block.index(outer_exit) < block.index(stages[0].group(0)):
            raise AssertionError("vmstat: Shell stage exit precedes task exit")

    if len(set(pids)) != 3:
        raise AssertionError("normal Shell commands did not run as distinct child tasks")
    if lines.count("RESULT shell session-complete") != 1:
        raise AssertionError("normal Shell did not complete exactly once")
