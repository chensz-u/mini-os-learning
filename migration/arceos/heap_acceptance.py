"""Replay the child's sparse-heap byte trace independently of the page-table implementation."""
import re


def expected_status(seed):
    values = {i: i + 1 for i in range(0, 128, 5)}
    pages = 64
    checksum = 0

    def rotate(value):
        return ((value << 3) | (value >> 13)) & 65535

    for _ in range(512):
        seed = (1664525 * seed + 1013904223) & 0xffffffff
        if seed < 1 << 29 or pages == 0:
            pages = (seed >> 8) % 65
            values = {i: value for i, value in values.items() if i < 2 * pages}
        else:
            i = (seed >> 8) % (2 * pages)
            checksum = rotate(checksum) ^ (values.get(i, 0) + i)
            if seed >= 1 << 31:
                values[i] = seed % 256
    for i in range(128):
        checksum = rotate(checksum) ^ values.get(i, 0)
    return 65536 + checksum


def verify_heap(rows, rounds, mode, baseline):
    events = iter(rows)

    def take(expected):
        row = next(events, '')
        if row != 'MINIOS ARCEOS ' + expected:
            raise AssertionError(f'heap model expected {expected}, got {row}')

    def fields(pattern):
        row = next(events, '')
        found = re.fullmatch('MINIOS ARCEOS ' + pattern, row)
        if not found:
            raise AssertionError(f'heap model expected {pattern}, got {row}')
        return found.groups()

    pages, heap = baseline
    take(rf'heap-model begin rounds={rounds} steps=512 pages={pages} heap={heap}')
    previous = 0
    for number in range(1, rounds + 1):
        seed = (0x6d2b79f5 * number) & 0xffffffff
        status = expected_status(seed)
        take(rf'heap-model round={number} seed={seed}')
        parent = int(fields(r'process launch case=heap-model pid=([1-9][0-9]*)')[0])
        owner, pid, actual_mode = fields(r'process fork parent=([1-9][0-9]*) child=([1-9][0-9]*) mode=(cow|eager)')
        if int(owner) != parent or actual_mode != mode:
            raise AssertionError('heap model fork belongs to a different parent or mode')
        child = int(pid)
        if not previous < parent < child:
            raise AssertionError('heap model process identity reused')
        previous = child
        take(rf'process parked parent={parent} target={child}')
        take(rf'process exit pid={child} status={status}')
        take(rf'process waited parent={parent} child={child} status={status}')
        take(rf'process exit pid={parent} status=23')
        take(rf'process collected case=heap-model pid={parent} status=23 slots=0 blocked_observed=true')
        take(rf'heap-model recovered round={number} pages={pages} heap={heap}')
    take(rf'heap-model complete rounds={rounds}')
    if next(events, None) is not None:
        raise AssertionError('extra heap model event')
