"""Strict evidence checks for the local pipe/fd and Shell scenarios."""
import re


def _once(text, marker):
    count = text.splitlines().count(marker)
    assert count == 1, f"missing/duplicate event: {marker!r} ({count})"


def _verify_wc_epipe_pipeline(text):
    command = "mini-os> cat review-big9.txt | wc | definitely-missing"
    lines = text.splitlines()
    starts = [i for i, line in enumerate(lines) if line == command]
    assert len(starts) == 1, "T34: missing unique large-input wc/EPIPE command"
    start = starts[0]
    finish = next((i for i in range(start + 1, len(lines))
                   if lines[i].startswith("mini-os> ")), len(lines))
    block = lines[start + 1:finish]
    assert "bytes=102400 lines=0" in lines[:start], "T34: large input size was not proven"
    assert block.count("wc: output failed=-32") == 1, "T34: wc did not report EPIPE"
    assert block.count("[task] wc exit=1") == 1, "T34: wc did not fail after output error"
    stage1 = [re.fullmatch(r"\[shell\] stage=1 child=([1-9][0-9]*) exit=1", line)
              for line in block]
    stage2 = [re.fullmatch(r"\[shell\] stage=2 child=([1-9][0-9]*) exit=127", line)
              for line in block]
    stage1 = [match for match in stage1 if match]
    stage2 = [match for match in stage2 if match]
    assert len(stage1) == len(stage2) == 1, "T34: Shell stage statuses do not match wc and final exec"
    assert stage1[0].group(1) != stage2[0].group(1), "T34: pipeline stages share a PID"
    task_index = block.index("[task] wc exit=1")
    stage1_index = block.index(stage1[0].group(0))
    stage2_index = block.index(stage2[0].group(0))
    assert task_index < stage1_index < stage2_index, "T34: wc/final-stage exit records are out of order"


def expected_sum(total=96 * 1024, start=0):
    value = 0
    for index in range(start, start + total):
        offset = index % 13
        byte = 0 if offset == 0 else 255 if offset == 1 else 10 if offset == 2 else (index * 37 + offset * 11) & 0xff
        value += byte
    return value


def expected_competition_sum(total=16 * 1024, writer=0):
    return sum((((index % 128) << 1) | writer) for index in range(total))


def verify(case, text, rules):
    text = text.replace("\r\n", "\n")
    if "USER PANIC" in text or "KERNEL PANIC" in text or "[kfault]" in text:
        raise AssertionError(f"{case}: unexpected panic/fatal kernel fault")
    if case == "T30":
        _once(text, "USER pipe fd dup2 shared-offset standard-close eof=ok epipe=ok")
        _once(text, "[task] pipe_fd exit=0")
        _once(text, "RESULT T30 complete")
    elif case == "T31":
        start = re.findall(r"^USER pipe start writer=([1-9][0-9]*) writer2=([1-9][0-9]*) reader=([1-9][0-9]*)$", text, re.M)
        assert len(start) == 1 and len(set(start[0])) == 3
        writer, writer2, reader = start[0]
        total = 96 * 1024
        expected = expected_sum(total)
        _once(text, f"USER pipe writer2 bytes={total // 2} sum={expected_sum(total // 2, total // 2)}")
        _once(text, f"USER pipe reader bytes={total} sum={expected}")
        _once(text, "USER pipe peer progress=ok")
        _once(text, f"USER pipe stream bytes={total} sum={expected} verified=binary-fifo")
        _once(text, "RESULT T31 complete")
        baseline = re.findall(r"^USER pipe resource-baseline frames=([0-9]+) heap=([0-9]+)$", text, re.M)
        restored = re.findall(r"^USER pipe resources frames=([0-9]+) heap=([0-9]+) restored=ok$", text, re.M)
        assert len(baseline) == len(restored) == 1
        assert baseline == restored, "T31 resources differ from the pre-test baseline"
        assert all(int(value) > 0 for value in baseline[0])
        events = text.splitlines()
        read_park = [i for i, line in enumerate(events) if re.fullmatch(rf"\[pipe\] parked pid={reader} operation=read", line)]
        read_resume = [i for i, line in enumerate(events) if re.fullmatch(rf"\[pipe\] resumed pid={reader} result=[1-9][0-9]*", line)]
        writer_pids = {writer, writer2}
        write_park = [i for i, line in enumerate(events) if any(re.fullmatch(rf"\[pipe\] parked pid={pid} operation=write", line) for pid in writer_pids)]
        write_resume = [i for i, line in enumerate(events) if any(re.fullmatch(rf"\[pipe\] resumed pid={pid} result=[1-9][0-9]*", line) for pid in writer_pids)]
        peer_exit = events.index("[task] pipe_stress exit=42")
        assert read_park and read_resume and min(read_park) < min(read_resume), "reader did not block then resume"
        assert write_park and write_resume, "writer never blocked on a full pipe"
        assert any(park < peer_exit < resume for park in write_park for resume in write_resume), \
            "peer did not progress between writer park and resume"
        assert events.count("[task] pipe_stress exit=42") == 1
        assert events.count("[task] pipe_stress exit=44") == 1
        assert events.count("[task] pipe_stress exit=0") == 2
        assert events.index(f"USER pipe writer2 bytes={total // 2} sum={expected_sum(total // 2, total // 2)}") < events.index("[task] pipe_stress exit=44")
        waiting = re.findall(r"^USER pipe competition waiting writer0=([1-9][0-9]*) writer1=([1-9][0-9]*) capacity=full$", text, re.M)
        assert len(waiting) == 1 and waiting[0][0] != waiting[0][1], "T31: writers were not observed waiting together"
        writer0, writer1 = waiting[0]
        boundary = events.index(f"USER pipe competition waiting writer0={writer0} writer1={writer1} capacity=full")
        for pid in (writer0, writer1):
            parks = [i for i, line in enumerate(events) if line == f"[pipe] parked pid={pid} operation=write"]
            resumes = [i for i, line in enumerate(events) if re.fullmatch(rf"\[pipe\] resumed pid={pid} result=[1-9][0-9]*", line)]
            assert parks and resumes and any(index < boundary for index in parks), \
                f"T31: writer {pid} did not block before the common drain"
            assert max(parks) < max(resumes), f"T31: writer {pid} has no wake after competition"
        for writer_id, pid, status in ((0, writer0, 60), (1, writer1, 61)):
            marker = f"USER pipe competition writer{writer_id} pid={pid} bytes=16384 sum={expected_competition_sum(writer=writer_id)}"
            _once(text, marker)
            _once(text, f"[task] pipe_stress exit={status}")
        _once(text, f"USER pipe competition stream bytes=32768 writer0=16384 writer1=16384 sum0={expected_competition_sum(writer=0)} sum1={expected_competition_sum(writer=1)} ordered=ok")
    elif case == "T32":
        baseline = re.findall(r"^USER pipe lifecycle baseline frames=([0-9]+) heap=([0-9]+)$", text, re.M)
        rounds = re.findall(r"^USER pipe lifecycle rounds=([0-9]+)$", text, re.M)
        complete = re.findall(r"^USER pipe lifecycle complete rounds=([0-9]+) frames=([0-9]+) heap=([0-9]+)$", text, re.M)
        assert len(baseline) == len(rounds) == len(complete) == 1
        assert rounds == ["100"] and complete[0][0] == "100", "T32 must execute exactly 100 lifecycle rounds"
        frames, heap = baseline[0]
        assert complete[0][1:] == (frames, heap), "T32 final resources differ from the warmed baseline"
        lines = text.splitlines()
        event_kinds = (
            "exec-success", "exec-failure", "dup2-retained", "dup2-replacement", "buffered-eof",
            "closed-reader-epipe", "reader-close-eof", "writer-close-epipe", "fault-owner-eof",
        )
        expected_events = {
            "exec-success": r"USER pipe lifecycle event round={round} kind=exec-success pid=([1-9][0-9]*) status=41",
            "exec-failure": r"USER pipe lifecycle event round={round} kind=exec-failure pid=([1-9][0-9]*) status=43 errno=-2 fd=retained",
            "dup2-retained": r"USER pipe lifecycle event round={round} kind=dup2-retained pid=([1-9][0-9]*) byte=100 status=56",
            "dup2-replacement": r"USER pipe lifecycle event round={round} kind=dup2-replacement pid=([1-9][0-9]*) epipe=-32 byte=114 reused=3/4 status=57",
            "buffered-eof": r"USER pipe lifecycle event round={round} kind=buffered-eof pid=([1-9][0-9]*) bytes=abc status=0",
            "closed-reader-epipe": r"USER pipe lifecycle event round={round} kind=closed-reader-epipe pid=([1-9][0-9]*) result=-32 status=0",
            "reader-close-eof": r"USER pipe lifecycle event round={round} kind=reader-close-eof pid=([1-9][0-9]*) result=0 status=0",
            "writer-close-epipe": r"USER pipe lifecycle event round={round} kind=writer-close-epipe pid=([1-9][0-9]*) result=-32 status=55",
            "fault-owner-eof": r"USER pipe lifecycle event round={round} kind=fault-owner-eof reader=([1-9][0-9]*) owner=([1-9][0-9]*) result=0 reader-status=0 owner-status=-11",
        }

        for round_number in range(1, 101):
            start_line = f"USER pipe lifecycle round={round_number} begin"
            start = [i for i, line in enumerate(lines) if line == start_line]
            resource_re = re.compile(
                rf"USER pipe lifecycle round={round_number} tasks=1 pipes=0 frames={frames} heap={heap} restored=ok"
            )
            resource = [i for i, line in enumerate(lines) if resource_re.fullmatch(line)]
            assert len(start) == len(resource) == 1 and start[0] < resource[0], \
                f"T32: missing/duplicate round or resource record {round_number}"
            begin, finish = start[0], resource[0]
            block = lines[begin + 1:finish]
            event_positions = []
            event_matches = {}
            for kind in event_kinds:
                pattern = re.compile(expected_events[kind].replace("{round}", str(round_number)))
                matches = [(index, pattern.fullmatch(line)) for index, line in enumerate(block)]
                matches = [(index, match) for index, match in matches if match]
                assert len(matches) == 1, f"T32: missing/duplicate {kind} event in round {round_number}"
                event_positions.append(matches[0][0])
                event_matches[kind] = matches[0][1]
            assert event_positions == sorted(event_positions), f"T32: lifecycle event order is wrong in round {round_number}"
            assert event_matches["fault-owner-eof"].group(1) != event_matches["fault-owner-eof"].group(2)

            replacement_pid = event_matches["dup2-replacement"].group(1)
            replacement_chain = (
                f"[pipe] parked pid={replacement_pid} operation=write",
                f"USER pipe close-wake waiting round={round_number} kind=dup2 pid={replacement_pid}",
                f"USER pipe close-wake close round={round_number} kind=dup2 pid={replacement_pid} endpoint=last-reader action=dup2 source=3 target=5",
                f"[pipe] resumed pid={replacement_pid} result=-32",
                f"USER pipe close-wake resumed round={round_number} kind=dup2 pid={replacement_pid} result=-32",
                "[task] pipe_lifecycle exit=57",
            )
            assert all(block.count(line) == 1 for line in replacement_chain), \
                f"T32: incomplete dup2 replacement wakeup in round {round_number}"
            replacement_positions = [block.index(line) for line in replacement_chain]
            assert replacement_positions == sorted(replacement_positions) and \
                event_positions[2] < replacement_positions[0] < replacement_positions[-1] < event_positions[3], \
                f"T32: dup2 replacement wakeup order is wrong in round {round_number}"

            for kind, operation, result, endpoint in (
                ("reader", "read", "0", "last-writer"),
                ("writer", "write", "-32", "last-reader"),
            ):
                waiting = f"USER pipe close-wake waiting round={round_number} kind={kind} pid="
                waiting_rows = [(index, line) for index, line in enumerate(block) if line.startswith(waiting)]
                assert len(waiting_rows) == 1, f"T32: missing {kind} Waiting confirmation in round {round_number}"
                waiting_index, waiting_line = waiting_rows[0]
                pid_match = re.fullmatch(rf"USER pipe close-wake waiting round={round_number} kind={kind} pid=([1-9][0-9]*)", waiting_line)
                assert pid_match
                pid = pid_match.group(1)
                park = f"[pipe] parked pid={pid} operation={operation}"
                resume = f"[pipe] resumed pid={pid} result={result}"
                close = f"USER pipe close-wake close round={round_number} kind={kind} pid={pid} endpoint={endpoint}"
                resumed = f"USER pipe close-wake resumed round={round_number} kind={kind} pid={pid} result={result}"
                assert block.count(park) == block.count(resume) == block.count(close) == block.count(resumed) == 1, \
                    f"T32: incomplete {kind} close-wake evidence in round {round_number}"
                assert block.index(park) < waiting_index < block.index(close) < block.index(resume) < block.index(resumed)
                event_pid = event_matches["reader-close-eof" if kind == "reader" else "writer-close-epipe"].group(1)
                assert event_pid == pid, f"T32: {kind} event PID mismatch in round {round_number}"

            kind = "fault-owner"
            waiting_re = re.compile(rf"USER pipe close-wake waiting round={round_number} kind=fault-owner pid=([1-9][0-9]*)")
            waiting_rows = [(index, waiting_re.fullmatch(line)) for index, line in enumerate(block)]
            waiting_rows = [(index, match) for index, match in waiting_rows if match]
            assert len(waiting_rows) == 1, f"T32: missing fault-owner Waiting confirmation in round {round_number}"
            wait_index, wait_match = waiting_rows[0]
            reader_pid = wait_match.group(1)
            owner_line = next((line for line in block if line.startswith(f"USER pipe close-wake owner-start round={round_number} ")), None)
            owner_match = re.fullmatch(rf"USER pipe close-wake owner-start round={round_number} reader=([1-9][0-9]*) owner=([1-9][0-9]*)", owner_line or "")
            assert owner_match and owner_match.group(1) == reader_pid and owner_match.group(2) != reader_pid
            park = f"[pipe] parked pid={reader_pid} operation=read"
            fault_exit = "[task] fault exit=-11"
            resume = f"[pipe] resumed pid={reader_pid} result=0"
            resumed = f"USER pipe close-wake resumed round={round_number} kind=fault-owner pid={reader_pid} result=0"
            assert block.count(park) == block.count(fault_exit) == block.count(resume) == block.count(resumed) == 1, \
                f"T32: missing fault-owner exit/wakeup evidence in round {round_number}"
            assert block.index(park) < wait_index < block.index(owner_line) < block.index(fault_exit) < block.index(resume) < block.index(resumed)
            fault_event = event_matches["fault-owner-eof"]
            assert (fault_event.group(1), fault_event.group(2)) == (reader_pid, owner_match.group(2))

        assert lines.count("[task] pipe_exec_check exit=41") == 100
        assert lines.count("[task] pipe_lifecycle exit=57") == 100
        assert lines.count("[task] fault exit=-11") == 100
        _once(text, "RESULT T32 complete")
    elif case == "T33":
        cross_baseline = re.findall(
            r"^USER pipe cross-page baseline frames=([0-9]+) heap=([0-9]+) data=([0-9]+) tables=([0-9]+) leaves=([0-9]+)$",
            text, re.M,
        )
        rollback = re.findall(
            r"^USER pipe cross-page rollback frames=([0-9]+) heap=([0-9]+) data=([0-9]+) tables=([0-9]+) leaves=([0-9]+) attempts=([0-9]+) fired=([0-9]+) install=([0-9]+) undo=([0-9]+) active=([0-9]+)$",
            text, re.M,
        )
        assert len(cross_baseline) == len(rollback) == 1
        assert rollback[0][:5] == cross_baseline[0], "T33 injected failure did not restore resources/mappings"
        assert rollback[0][5:] == ("4", "1", "1", "1", "0"), "T33 rollback failpoint/undo evidence mismatch"
        _once(
            text,
            "USER pipe cross-page retry repeated=no-growth data=" + cross_baseline[0][2]
            + " tables=" + str(int(cross_baseline[0][3]) + 2) + " leaves=" + cross_baseline[0][4]
            + " retained-empty-tables=2 shrink=ok",
        )
        _once(text, "USER pipe wrapped read=-12 fired=1 retry=0123456789abcdef")
        _once(text, "USER pipe publish-failure injected=1 released=ok retry=ok active=0")
        _once(text, "USER pipe startup-gate begin blockers=6")
        _once(text, "USER pipe startup-gate partial-fork=EAGAIN children=1 started=0 blockers=6 reaped=ok gates=0 resources=restored")
        final = re.findall(r"^USER pipe failure paths=fd-capacity,cow,cross-page,ENOMEM,pool,startup-gate resources=restored frames=([0-9]+) heap=([0-9]+)$", text, re.M)
        assert len(final) == 1 and all(int(value) > 0 for value in final[0])
        baseline = re.findall(r"^USER pipe failure baseline frames=([0-9]+) heap=([0-9]+)$", text, re.M)
        assert baseline == final, "T33 resources differ from the pre-test baseline"
        events = text.splitlines()
        begin = events.index("USER pipe startup-gate begin blockers=6")
        waiting = events.index("USER pipe startup-gate all-waiting=6")
        end = events.index("USER pipe startup-gate partial-fork=EAGAIN children=1 started=0 blockers=6 reaped=ok gates=0 resources=restored")
        assert begin < waiting < end
        parks = events[begin:waiting]
        launch = events[waiting:end]
        assert sum(bool(re.fullmatch(r"\[pipe\] parked pid=[1-9][0-9]* operation=read", line)) for line in parks) == 6
        assert "[shell] fork stage 1 failed=-11 (EAGAIN)" in launch
        assert launch.count("[task] pipe_failure exit=125") == 1
        assert not any("gateprobe" in line for line in launch)
        assert events.count("[task] pipe_failure exit=0") == 9
        _once(text, "USER pipe failure paths=fd-capacity,cow,cross-page,ENOMEM,pool,startup-gate resources=restored frames=" + final[0][0] + " heap=" + final[0][1])
        _once(text, "RESULT T33 complete")
    elif case == "T34":
        assert "[timer] tick=" not in text, "T34: Shell emitted verbose timer diagnostics"
        phase = rules.get("phase")
        _once(text, "RESULT T34 session-complete")
        if phase == "write-and-shell":
            assert re.search(r"USER shell argv argc=3 arg0=argvcheck arg1=alpha arg2=beta\n\[task\] argvcheck exit=0\n\[shell\] stage=0 child=[1-9][0-9]* exit=0", text), \
                "T34: execv did not preserve shell command arguments"
            assert re.search(r"USER shell argv quoted=ok empty=utf8 operators=literal backslash=literal\n\[task\] argvcheck exit=0\n\[shell\] stage=0 child=[1-9][0-9]* exit=0", text), \
                "T34: quoted, empty, UTF-8 or backslash arguments changed"
            for content in ["bytes=6 lines=0", "abcXYZ", "AabcXYZ", "a|b > c", "你好"]:
                assert re.search(re.escape(content) + r"\n?\[task\] cat exit=0\n\[shell\] stage=0 child=[1-9][0-9]* exit=0", text), \
                    f"T34: raw cat output missing for {content!r}"
            _verify_wc_epipe_pipeline(text)
            assert "[shell] syntax error: OutputNotLast" in text
            assert "[shell] exec failed=-2 (ENOENT)" in text
            assert "cat: open failed=-2" in text
            assert "sum: invalid integer" in text
            assert "help history shutdown" in text
        elif phase == "read-after-restart":
            for content in ["bytes=6 lines=0", "AabcXYZ", "original"]:
                assert re.search(re.escape(content) + r"\n?\[task\] cat exit=0\n\[shell\] stage=0 child=[1-9][0-9]* exit=0", text), \
                    f"T34: persisted output missing after restart: {content!r}"
        else:
            raise AssertionError("T34: missing phase contract")
    elif case == "T35":
        lines = text.splitlines()
        expected = [
            ("success", 0, 0, "bytes=7 lines=1"),
            ("closed", 1, -9, None),
            ("wrong-direction", 1, -9, None),
            ("epipe", 1, -32, None),
            ("enospc", 1, -28, None),
        ]
        cursor = 0
        for case_name, status, errno, output in expected:
            begin_re = rf"USER wc probe begin case={case_name} pid=([1-9][0-9]*) expected_status={status} expected_errno={errno}"
            end_re = rf"USER wc probe end case={case_name} pid=([1-9][0-9]*) status={status} expected_status={status} expected_errno={errno}"
            begins = [(i, re.fullmatch(begin_re, line)) for i, line in enumerate(lines)]
            ends = [(i, re.fullmatch(end_re, line)) for i, line in enumerate(lines)]
            begins = [(i, m) for i, m in begins if m]
            ends = [(i, m) for i, m in ends if m]
            assert len(begins) == len(ends) == 1 and cursor <= begins[0][0] < ends[0][0], \
                f"T35: missing, duplicate, or reordered wc case {case_name}"
            begin_index, begin_match = begins[0]
            end_index, end_match = ends[0]
            assert begin_match.group(1) == end_match.group(1), f"T35: wc PID changed across {case_name} case"
            block = lines[begin_index + 1:end_index]
            if status == 0:
                assert output in block and block.count("[task] wc exit=0") == 1, \
                    "T35: successful wc output/exit missing"
                assert not any(line.startswith("wc: output failed=") for line in block)
            else:
                assert block.count(f"wc: output failed={errno}") == 1, \
                    f"T35: {case_name} errno was not reported"
                assert block.count("[task] wc exit=1") == 1, \
                    f"T35: {case_name} did not exit nonzero"
                assert "[task] wc exit=0" not in block, f"T35: {case_name} incorrectly reported success"
            cursor = end_index + 1
        _once(text, "USER wc probe results success=0 closed=1 wrong-direction=1 epipe=1 enospc=1")
        _once(text, "RESULT T35 complete")
    else:
        raise AssertionError(f"unknown pipe case {case}")
