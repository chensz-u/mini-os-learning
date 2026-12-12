"""Correlate user observations with actual ArceOS process records on one disk boot."""
import re


def one(lines, pattern):
    found = [match for line in lines if (match := re.fullmatch(pattern, line))]
    if len(found) != 1:
        raise ValueError(f'expected one {pattern!r}, got {len(found)}')
    return found[0]


def ordered(lines, *events):
    if any(lines.count(event) != 1 for event in events):
        raise ValueError(f'missing or duplicate lifecycle event: {events}')
    positions = [lines.index(event) for event in events]
    if positions != sorted(positions):
        raise ValueError(f'out of order: {events}')


def reaped(lines, root, pid, status):
    fork = f'MINIOS ARCEOS process fork parent={root} child={pid} mode=cow'
    exit_line = f'MINIOS ARCEOS process exit pid={pid} status={status}'
    wait = f'MINIOS ARCEOS process waited parent={root} child={pid} status={status}'
    ordered(lines, fork, exit_line, wait)
    return exit_line, wait


def verify_fd(lines, root):
    result = 'USER fd exec fd=3 byte=b write=-9 exit=24'
    phases = {
        'shared': ('USER fd shared bytes=abc exit=21 implicit-close=ok', 21),
        'independent': ('USER fd independent bytes=ab/ab', None),
        'parent-close': ('USER fd parent-close old=b reused=ab closed=-9 exit=22', 22),
        'child-close': ('USER fd child-close parent=c reused=a closed=-9 exit=23', 23),
        'exec': ('USER fd exec-parent byte=c exit=24', 24),
        'orphan': ('USER fd orphan parent=0 byte=b write=-9 exit=32', 31),
    }
    base = one(lines, r'USER fd baseline frames=(\d+) heap=(\d+)')
    summaries = [record for record, _ in phases.values()]
    if any(lines.count(line) != 8 for line in summaries) or lines.count(result) != 9:
        raise ValueError('missing or extra fd lifecycle result')
    markers = [base[0]]
    for round_no in range(8):
        markers.extend(f'USER fd phase {name} round={round_no}' for name in phases)
        markers.append(f'USER fd round={round_no} tasks=1 frames={base[1]} heap={base[2]} restored=ok')
    markers.append('USER fd lifecycle rounds=8 complete')
    ordered(lines, *markers)
    before = lines[:lines.index(markers[0])]
    def child(block, status):
        pid = one(block, rf'MINIOS ARCEOS process waited parent={root} child=([1-9]\d*) status={status}')[1]
        return pid, *reaped(block, root, pid, status)
    def successful_exec(block, pid, exit_line):
        committed = one(block, rf'MINIOS ARCEOS exec committed pid={pid} api=221 .*')[0]
        ordered(block, committed, result, exit_line)
    pid, exit_line, _ = child(before, 24)
    successful_exec(before, pid, exit_line)
    for start, end in zip(markers, markers[1:]):
        if not start.startswith('USER fd phase '):
            continue
        phase = start.split()[3]
        block = lines[lines.index(start) + 1:lines.index(end)]
        summary, status = phases[phase]
        if phase == 'independent':
            ordered(block, summary)
            continue
        pid, exit_line, wait = child(block, status)
        if phase == 'exec':
            successful_exec(block, pid, exit_line)
            failed, _, waited = child(block, 25)
            ordered(block, wait, summary, f'MINIOS ARCEOS exec rejected pid={failed} error=-2', waited,
                    'USER fd exec-failed=-2 child=b parent=c write=-9 exit=25')
        elif phase == 'orphan':
            nested = one(block, rf'MINIOS ARCEOS process fork parent={pid} child=([1-9]\d*) mode=cow')
            ordered(block, nested[0], exit_line, summary,
                    f'MINIOS ARCEOS process exit pid={nested[1]} status=32',
                    f'MINIOS ARCEOS process orphan-reaped pid={nested[1]} status=32')
        else:
            ordered(block, wait, summary)
    return dict(rounds=8, frames=int(base[1]), heap=int(base[2]))


PIPE_EVENTS = (
    ('exec-success', 'status=41', 41),
    ('exec-failure', 'status=43 errno=-2 fd=retained', 43),
    ('dup2-retained', 'byte=100 status=56', 56),
    ('dup2-replacement', 'epipe=-32 byte=114 reused=3/4 status=57', 57),
    ('buffered-eof', 'bytes=abc status=0', 0),
    ('closed-reader-epipe', 'result=-32 status=0', 0),
    ('reader-close-eof', 'result=0 status=0', 0),
    ('writer-close-epipe', 'result=-32 status=55', 55),
)


def verify_fault_owner(phase, root, number):
    prefix = f'USER pipe lifecycle event round={number} kind='
    match = one(phase, prefix + r'fault-owner-eof reader=([1-9]\d*) owner=([1-9]\d*) result=0 reader-status=0 owner-status=-11')
    reader, owner = match.groups()
    _, waited = reaped(phase, root, reader, 0)
    owner_exit, _ = reaped(phase, root, owner, -11)
    trap = one(phase, rf'MINIOS ARCEOS user trap pid={owner} cause=2 pc=0x[0-9a-f]+ value=0x[0-9a-f]+ status=-11')
    ordered(phase, f'USER pipe close-wake waiting round={number} kind=fault-owner pid={reader}',
            f'USER pipe close-wake owner-start round={number} reader={reader} owner={owner}',
            trap[0], owner_exit, f'USER pipe close-wake resumed round={number} kind=fault-owner pid={reader} result=0',
            waited, match[0])


def verify_pipe(lines, root):
    base = one(lines, r'USER pipe lifecycle baseline frames=(\d+) heap=(\d+)')
    starts = [f'USER pipe lifecycle round={i} begin' for i in range(1, 101)]
    ends = [f'USER pipe lifecycle round={i} tasks=1 pipes=0 frames={base[1]} heap={base[2]} restored=ok' for i in range(1, 101)]
    # Locate the round delimiters once, even for a hundred-round guest log.
    delimiters = [base[0], 'USER pipe lifecycle rounds=100']
    for start, end in zip(starts, ends):
        delimiters.extend([start, end])
    delimiters.append(f'USER pipe lifecycle complete rounds=100 frames={base[1]} heap={base[2]}')
    keys = set(delimiters)
    positions = [(i, line) for i, line in enumerate(lines) if line in keys]
    if [line for _, line in positions] != delimiters:
        raise ValueError('pipe round boundaries or resource recovery differ from baseline')
    for i in range(100):
        number = i + 1
        block = lines[positions[2 + 2*i][0] + 1:positions[3 + 2*i][0]]
        prefix = f'USER pipe lifecycle event round={number} kind='
        if sum(row.startswith('USER pipe lifecycle event ') for row in block) != 9:
            raise ValueError(f'wrong pipe event count in round {number}')
        cursor = 0
        for kind, fields, status in PIPE_EVENTS:
            match = one(block, prefix + rf'{kind} pid=([1-9]\d*) ' + re.escape(fields))
            pid = match[1]
            stop = block.index(match[0])
            phase = block[cursor:stop]
            _, waited = reaped(phase, root, pid, status)
            if kind == 'exec-success':
                committed = one(phase, rf'MINIOS ARCEOS exec committed pid={pid} api=1008 .*')[0]
                ordered(phase, committed, 'USER pipe exec fd=3 bytes=exec', waited)
            if kind == 'exec-failure':
                ordered(phase, f'MINIOS ARCEOS exec rejected pid={pid} error=-2', waited)
            if kind in ('dup2-replacement', 'reader-close-eof', 'writer-close-epipe'):
                role = kind.split('-')[0]
                endpoint = {'dup2': 'last-reader action=dup2 source=3 target=5', 'reader': 'last-writer', 'writer': 'last-reader'}[role]
                outcome = 0 if role == 'reader' else -32
                ordered(phase, f'USER pipe close-wake waiting round={number} kind={role} pid={pid}',
                        f'USER pipe close-wake close round={number} kind={role} pid={pid} endpoint={endpoint}',
                        f'USER pipe close-wake resumed round={number} kind={role} pid={pid} result={outcome}', waited)
            cursor = stop + 1
        phase = block[cursor:]
        verify_fault_owner(phase, root, number)
    return dict(rounds=100, frames=int(base[1]), heap=int(base[2]))


def verify(name, text):
    lines = text.splitlines()
    if any(msg in text for msg in ('USER PANIC', 'panicked at', 'Unhandled trap', 'MINIOS ARCEOS user fault')):
        raise ValueError('unexpected panic or page fault')
    queues = one(lines, r'MINIOS ARCEOS io queues cold_pages=(\d+) cold_heap=(\d+) warm_pages=(\d+) warm_heap=(\d+) repeat_pages=(\d+) repeat_heap=(\d+)')
    if queues.groups()[2:4] != queues.groups()[4:6]:
        raise ValueError('repeated scheduler warmup changed resource baseline')
    root = one(lines, r'MINIOS ARCEOS process launch case=io-init pid=([1-9]\d*)')[1]
    ordered(lines, f'MINIOS ARCEOS process exit pid={root} status=0', 'MINIOS ARCEOS io-init stopped status=0')
    traps = sum(line.startswith('MINIOS ARCEOS user trap ') for line in lines)
    if traps != (100 if name == 'pipe' else 0):
        raise ValueError('unexpected user trap count')
    return verify_pipe(lines, root) if name == 'pipe' else verify_fd(lines, root)
