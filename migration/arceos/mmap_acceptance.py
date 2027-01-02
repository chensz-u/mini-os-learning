"""Bind the private mapping assertions to the children and their actual traps."""
import re
from io_acceptance import one


def verify_mmap(text, sector, mode='cow'):
    lines = text.splitlines()
    if any(bad in text for bad in ('PANIC', 'panicked at', 'Unhandled trap', 'MINIOS ARCEOS user trap',
                                   'MINIOS ARCEOS disk state=aborted', '#' * 256)):
        raise ValueError('unexpected panic, disk error or trap')
    launch = one(lines, r'MINIOS ARCEOS process launch case=io-init pid=([1-9]\d*)')
    root = launch[1]
    start = lines.index(launch[0])
    prefixes = ('MINIOS ARCEOS disk error', 'USER mmap ', 'MINIOS ARCEOS user fault ', 'MINIOS ARCEOS exec ',
                'MINIOS ARCEOS io-init stopped')
    if any(row.startswith(prefixes) for row in lines[:start]):
        raise ValueError('unexpected mapping event before launch')
    events = iter(row for row in lines[start+1:] if row.startswith(prefixes) or
                  (row.startswith('MINIOS ARCEOS process ') and not row.startswith('MINIOS ARCEOS process parked ')))

    def take(pattern):
        row = next(events, '')
        match = re.fullmatch(pattern, row)
        if not match:
            raise ValueError(f'mmap expected {pattern}, got {row}')
        return match

    pids = {root}

    def fork():
        child = take(rf'MINIOS ARCEOS process fork parent={root} child=([1-9]\d*) mode={mode}')[1]
        if child in pids:
            raise ValueError('duplicate child')
        pids.add(child)
        return child

    def wait(child, status):
        take(f'MINIOS ARCEOS process exit pid={child} status={status}')
        take(f'MINIOS ARCEOS process waited parent={root} child={child} status={status}')

    take('USER mmap anon reserved=3 touched=2 released=2')
    take('USER mmap zero leaves=64 physical=1')
    take('USER mmap zero store=71 copyout=pq physical=4 survivor=72 refault=0 released=64')
    take('USER mmap ranges invalid=15 collision=-22 split=10/0/12 reuse=1')
    take('USER mmap file offset=4096 cursor=A private=P disk=B tail=t/0 pins=1 fds=0')
    child = fork()
    take(f'USER mmap child pid={child} private=C lazy=l/0')
    wait(child, 41)
    take(f'USER mmap parent child={child} private=P lazy=t new=n reaped=41 pins=0')
    take('USER mmap mixed zero=3 file=abc heap=0 lazy=1')
    take('USER mmap copy eof=-5 published=0 same-fd=abc cursor=d wrapped=-5 kept=0 pipe=abcdef')

    for case, access, status in [('cold-ro', 'write', -11), ('hot-ro', 'write', -11),
                                 ('eof', 'read', -7), ('removed', 'read', -11)]:
        addr = take(rf'USER mmap fault case={case} address=(0x[0-9a-f]+)')[1]
        if case == 'cold-ro':
            base = int(addr, 16)
        if base < 4096 or base % 4096 or int(addr, 16) != base + (4096 if case == 'eof' else 0):
            raise ValueError('wrong page in fault sequence')
        child = fork()
        take(f'MINIOS ARCEOS user fault pid={child} access={access} address={addr} status={status}')
        wait(child, status)
        take(f'USER mmap resumed case={case} pid={child} status={status}')

    child = fork()
    take(f'USER mmap protect child={child} middle=22')
    wait(child, 43)
    addr = take(r'USER mmap fault case=protect address=(0x[0-9a-f]+)')[1]
    child = fork()
    take(f'MINIOS ARCEOS user fault pid={child} access=write address={addr} status=-11')
    wait(child, -11)
    take(f'USER mmap resumed case=protect pid={child} status=-11')
    take(f'USER mmap protect parent={root} middle=b restored=a gap=-12 neighbors=12/34')

    child = fork()
    take(f'MINIOS ARCEOS exec rejected pid={child} error=-2')
    take(f'USER mmap exec pid={child} rejected=-2 byte=e')
    commit = take(f'MINIOS ARCEOS exec committed pid={child} api=1008 '
                  r'old_root=(0x[0-9a-f]+) new_root=(0x[0-9a-f]+) argc=2 entry=0x[0-9a-f]+ sp=0x[0-9a-f]+')
    if int(commit[1], 16) == int(commit[2], 16):
        raise ValueError('exec did not switch roots')
    take(f'USER mmap replaced pid={child} old=-14 pins=0')
    wait(child, 42)
    take("USER mmap console eof=-5 emitted=0 published=0")
    child = fork()
    take(f'USER mmap discard child={child} reloaded=0/f')
    wait(child, 44)
    take(f'USER mmap discard parent={root} residency=000/101/000 private=73/P alias=0/1 cross=001/111 gap=-12')
    addr = take(r'USER mmap fault case=io address=(0x[0-9a-f]+)')[1]
    child = fork()
    take(f'MINIOS ARCEOS disk error op=read sector={sector} errno=-5')
    take(f'MINIOS ARCEOS user fault pid={child} access=read address={addr} status=-7')
    wait(child, -7)
    take(f'USER mmap resumed case=io pid={child} status=-7')
    take('USER mmap io retry=7f454c46 released=1')
    fields = ('pages', 'heap', 'data', 'tables', 'blocks', 'inodes')
    baseline = take('USER mmap baseline ' + ' '.join(rf'{key}=([1-9]\d*)' for key in fields))
    counts = baseline[0].split('baseline ')[1]
    for i in range(1, 9):
        take(f'USER mmap restored round={i} {counts}')
    take(f'MINIOS ARCEOS process exit pid={root} status=0')
    take('MINIOS ARCEOS io-init stopped status=0')
    if next(events, None) is not None:
        raise ValueError('trailing mapping event')
    return dict(root=int(root), mode=mode, rounds=8, children=len(pids)-1,
                baseline=dict(zip(fields, map(int, baseline.groups()))))
