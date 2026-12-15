"""Check a full chain of child waits and one word wait with one deadline."""
import re

from io_acceptance import one


def verify_timers(text, mode='cow'):
    if re.search(r'panic|Unhandled trap|MINIOS ARCEOS (disk (error|state=aborted)|user (fault|trap)|exit writeback)', text, re.I):
        raise ValueError('unexpected failure during timer test')
    lines = text.splitlines()
    launch = one(lines, r'MINIOS ARCEOS process launch case=io-init pid=([1-9]\d*)')
    start = lines.index(launch[0])
    if any(row.startswith(('USER timers ', 'MINIOS ARCEOS io-init stopped')) for row in lines[:start]):
        raise ValueError('timer activity before launch')
    events = iter(line for line in lines[start:]
                  if line.startswith(('USER timers ', 'MINIOS ARCEOS process ', 'MINIOS ARCEOS io-init stopped'))
                  and not line.startswith('MINIOS ARCEOS process parked '))

    def take(pattern):
        line = next(events, '')
        match = re.fullmatch(pattern, line)
        if not match:
            raise ValueError(f'expected {pattern}, got {line}')
        return tuple(map(int, match.groups()))

    root, = take(r'MINIOS ARCEOS process launch case=io-init pid=([1-9]\d*)')
    seen = {root}
    baseline = None
    latest = 0
    for i in range(2):
        take(f'USER timers round={i}')
        chain = [root]
        for _ in range(7):
            child, = take(fr'MINIOS ARCEOS process fork parent={chain[-1]} child=([1-9]\d*) mode={mode}')
            if child in seen:
                raise ValueError('repeated child PID')
            seen.add(child)
            chain.append(child)
        leaf = chain[-1]
        take(f'MINIOS ARCEOS process fork-rejected parent={leaf} error=-11 slots=8')
        deadline, = take(r'USER timers gate=7 deadline=(\d+)')
        observed, end = take(fr'USER timers leaf={leaf} parked=7 observed=(\d+) end=(\d+) timeout=-110 mask=127')
        if not latest < observed < deadline <= end:
            raise ValueError('invalid simultaneous wait interval')
        latest = end
        for level in reversed(range(7)):
            parent, child = chain[level:level+2]
            status = 81 + level
            take(f'MINIOS ARCEOS process exit pid={child} status={status}')
            take(f'MINIOS ARCEOS process waited parent={parent} child={child} status={status}')
            resumed, = take(fr'USER timers parent={parent} child={child} end=(\d+) timeout=-110 kept=12345 code={status}')
            if resumed < deadline:
                raise ValueError('parent returned before deadline')
            latest = max(latest, resumed)
        stable = take(fr'USER timers stable round={i} tasks=1 pages=(\d+) heap=(\d+) data=(\d+) tables=(\d+)')
        if not all(stable) or (baseline and stable != baseline):
            raise ValueError('resources changed between chains')
        baseline = stable
    take(f'MINIOS ARCEOS process exit pid={root} status=0')
    take('MINIOS ARCEOS io-init stopped status=0')
    if next(events, None) is not None:
        raise ValueError('trailing lifecycle event')
    return dict(mode=mode, root=root, parents=7, rounds=2, stable=baseline)
