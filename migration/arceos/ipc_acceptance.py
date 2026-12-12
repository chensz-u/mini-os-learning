"""Verify user memory and wait status lifetimes on a single guest boot."""
import re
from io_acceptance import one


def verify_ipc(text, mode='cow'):
    if re.search(r'panic|Unhandled trap|MINIOS ARCEOS (disk (error|state=aborted)|user trap|exit writeback)', text, re.I):
        raise ValueError('unexpected disk failure, trap or panic')
    lines = text.splitlines()
    launch = one(lines, r'MINIOS ARCEOS process launch case=io-init pid=([1-9]\d*)')
    parent = launch[1]
    start = lines.index(launch[0])
    markers = ('USER ipc ', 'MINIOS ARCEOS user fault ', 'MINIOS ARCEOS io-init stopped', 'MINIOS ARCEOS exec ')
    if any(row.startswith(markers) for row in lines[:start]):
        raise ValueError('ipc activity before launch')
    events = iter(row for row in lines[start+1:] if row.startswith(markers) or
                  (row.startswith('MINIOS ARCEOS process ') and not row.startswith('MINIOS ARCEOS process parked ')))

    def take(pattern):
        row = next(events, '')
        result = re.fullmatch(pattern, row)
        if not result:
            raise ValueError(f'expected {pattern}, got {row}')
        return result.groups()

    children = []

    def fork():
        child, = take(fr'MINIOS ARCEOS process fork parent={parent} child=([1-9]\d*) mode={mode}')
        if child == parent or child in children:
            raise ValueError('duplicate child')
        children.append(child)
        return child

    def wait(child, status):
        take(f'MINIOS ARCEOS process waited parent={parent} child={child} status={status}')

    baseline = None
    for i, status in enumerate((51, -11, 53)):
        child = fork()
        live, tables = map(int, take(fr'USER ipc touched pid={child} pages=64 data=(\d+) tables=(\d+)'))
        if status == -11:
            take(fr'MINIOS ARCEOS user fault pid={child} access=write address=0x[0-9a-f]+ status=-11')
        take(f'MINIOS ARCEOS process exit pid={child} status={status}')
        data, remaining, pt, final = map(int, take(fr'USER ipc zombie pid={child} tasks={i+2} data=(\d+)/(\d+) tables=(\d+)/(\d+)'))
        if not (0 < data == remaining <= live - 64 and 0 < pt == final < tables):
            raise ValueError('child retained memory before wait or never faulted in its pages')
        if baseline and baseline != (data, pt):
            raise ValueError('zombie baseline drift')
        baseline = data, pt
    take(f'MINIOS ARCEOS process wait-rejected parent={parent} target={children[0]} error=-14')
    for i, status in ((2, 53), (0, 51), (1, -11)):
        wait(children[i], status)
    take(f'USER ipc retired count=3 bad-status=-14 tasks=1 copies=0 reused={int(mode == "cow")}')
    take(f'MINIOS ARCEOS process exit pid={parent} status=0')
    take('MINIOS ARCEOS io-init stopped status=0')
    if next(events, None) is not None:
        raise ValueError('unexpected trailing ipc event')
    return dict(mode=mode, root=int(parent), children=len(children), baseline=baseline)
