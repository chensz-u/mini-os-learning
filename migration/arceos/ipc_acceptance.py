"""Verify user memory and wait status lifetimes on a single guest boot."""
import re
from io_acceptance import one


def verify_ipc(text, mode='cow', deadline_rounds=8):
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

    def fork(owner=parent):
        child, = take(fr'MINIOS ARCEOS process fork parent={owner} child=([1-9]\d*) mode={mode}')
        if child == parent or child in children:
            raise ValueError('duplicate child')
        children.append(child)
        return child

    def wait(child, status, owner=parent):
        take(f'MINIOS ARCEOS process waited parent={owner} child={child} status={status}')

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
    peer = fork()
    take(f'USER ipc sent pid={peer} hot=C private=c dropped=2 replacement=X')
    take(f'USER ipc received child={peer} hot=C private=p bytes=abcdef ro=-14 pending=q wrote=E')
    take(f'USER ipc reply pid={peer} cold=E refault=d private=c wrote=B')
    take(f'MINIOS ARCEOS process exit pid={peer} status=54')
    wait(peer, 54)
    counts = tuple(map(int, take(fr'USER ipc released child={peer} peer=B data=(\d+)/(\d+)/(\d+)/(\d+) reuse=0')))
    data = baseline[0] - 1  # the previous stage unmapped its last private page
    if counts != (data, data + 6, data + 4, data):
        raise ValueError('partial or final release changed frame ownership')
    take('USER ipc invalid=4 no-space=-12')

    replaced = fork()
    take(f'MINIOS ARCEOS exec rejected pid={replaced} error=-2')
    take(f'USER ipc exec pid={replaced} rejected=-2 retained=K')
    old, new = take(f'MINIOS ARCEOS exec committed pid={replaced} api=1008 '
                    r'old_root=(0x[0-9a-f]+) new_root=(0x[0-9a-f]+) argc=2 entry=0x[0-9a-f]+ sp=0x[0-9a-f]+')
    if int(old, 16) == int(new, 16):
        raise ValueError('exec kept its old root')
    take(f'USER ipc exec detached={replaced} waiter=-32 ack=R')
    take(f'USER ipc replaced pid={replaced} old=-14 fresh=0 wrote=N')
    take(f'MINIOS ARCEOS process exit pid={replaced} status=56')
    wait(replaced, 56)
    take(f'USER ipc exec joined child={replaced} observed=K')

    take('USER ipc compare mismatch=-11')
    take('USER ipc word invalid=6 missing=-14 alone=-32 early=0 cold=3')
    readers = [fork(), fork()]
    take(f'USER ipc word blocked={readers[0]},{readers[1]} batch=2 neighbors=0 value=2147483655')
    first, = take(r'MINIOS ARCEOS process exit pid=([1-9]\d*) status=61')
    if first not in readers:
        raise ValueError('word wake returned an unrelated process')
    readers.remove(first)
    last, = readers
    wait(first, 61)
    take(f'USER ipc word first={first} pending={last} count=1 still-blocked=1')
    take(f'MINIOS ARCEOS process exit pid={last} status=61')
    wait(last, 61)
    take(f'USER ipc word last={last} count=1 duplicate=0')
    for status, event in [(62, 'unmapped=-32 replacement=0'), (63, 'exited=-32')]:
        peer = fork()
        take(f'MINIOS ARCEOS process exit pid={peer} status={status}')
        wait(peer, status)
        take(f'USER ipc word detached={peer} {event}')

    later = fork()
    earlier = fork()
    take(f'MINIOS ARCEOS process exit pid={earlier} status=66')
    wait(earlier, 66)
    take(f'USER ipc fifo registered={earlier},{later} first={earlier} status=66')
    take(f'MINIOS ARCEOS process exit pid={later} status=66')
    wait(later, 66)

    take('USER ipc timed mismatch=-11 alone=-32 invalid=4 cold=1')
    early = fork()
    short = fork()
    start, deadline, end = map(int, take(
        fr'USER ipc idle pid={short} peers=2 start=(\d+) deadline=(\d+) end=(\d+) timeout=-110 retry=-110'))
    if start <= 0 or deadline - start != 40_000_000 or end < deadline:
        raise ValueError('incorrect monotonic deadline or early timeout')
    take(f'MINIOS ARCEOS process exit pid={short} status=67')
    wait(short, 67)
    take(f'MINIOS ARCEOS process exit pid={early} status=68')
    wait(early, 68)
    take(f'USER ipc timed early={early} count=1 stale=0 cold=1')
    detached = fork()
    take(f'MINIOS ARCEOS process exit pid={detached} status=69')
    wait(detached, 69)
    take(f'USER ipc timed detached={detached} wait=-32')

    target, sibling = fork(), fork()
    take(f'MINIOS ARCEOS process exit pid={sibling} status=73')
    elapsed, = take(fr'USER ipc join target={target} other={sibling} elapsed_ns=(\d+) timeout=-110 status=12345 poll=-11')
    if int(elapsed) < 40_000_000:
        raise ValueError('waitpid timed out before the requested deadline')
    take(f'MINIOS ARCEOS process wait-rejected parent={parent} target={sibling} error=-14')
    wait(sibling, 73)
    take(f'USER ipc join any={sibling} status=73 expired=-110 kept=73')
    take(f'USER ipc join observed parent={parent} child={target}')
    take(f'MINIOS ARCEOS process exit pid={target} status=72')
    wait(target, 72)
    take(f'USER ipc join retry={target} status=72 duplicate=-10 kept=72 invalid=-22')

    stable = None
    for i in range(9):
        middle = fork()
        leaf = fork(middle)
        code = 0x01020300 + i
        take(f'MINIOS ARCEOS process exit pid={leaf} status={code}')
        take(f'MINIOS ARCEOS process wait-rejected parent={middle} target={leaf} error=-14')
        wait(leaf, code, middle)
        take(f'MINIOS ARCEOS process exit pid={middle} status=55')
        wait(middle, 55)
        take(f'USER ipc relay round={i} child={middle} byte={100+i} status={code} signaled=1 cold=2 released=2')
        tag = 'baseline' if not i else f'stable round={i}'
        resources = tuple(map(int, take(fr'USER ipc {tag} pages=(\d+) heap=(\d+) data=(\d+) tables=(\d+)')))
        if not i:
            if min(resources) < 1 or resources[2:] != (data, baseline[1]):
                raise ValueError('invalid IPC resource baseline')
            stable = resources
        elif resources != stable:
            raise ValueError(f'IPC leak in round {i}: {resources} vs {stable}')
    owner = fork()
    orphan = fork(owner)
    address, = take(fr'USER ipc owner={owner} blocked={orphan} address=(0x[0-9a-f]+)')
    take(f'MINIOS ARCEOS user fault pid={owner} access=write address={address} status=-11')
    take(f'MINIOS ARCEOS process exit pid={owner} status=-11')
    take(f'USER ipc orphan={orphan} parent=0 wait=-32 cold=1 value=77')
    take(f'MINIOS ARCEOS process exit pid={orphan} status=65')
    # The collector drops the table lock after removing the orphan, before
    # logging it. The supervisor can reap the owner in that interval.
    if {next(events, None), next(events, None)} != {
        f'MINIOS ARCEOS process orphan-reaped pid={orphan} status=65',
        f'MINIOS ARCEOS process waited parent={parent} child={owner} status=-11',
    }:
        raise ValueError('missing or mismatched orphan and owner cleanup')
    final = take(r'USER ipc fault-detach tasks=1 pages=(\d+) heap=(\d+) data=(\d+) tables=(\d+)')
    if tuple(map(int, final)) != stable:
        raise ValueError('orphan cleanup changed resources')
    worker = fork()
    active = None
    last = 0
    stride = max(1, deadline_rounds // 64)
    for i in range(deadline_rounds + 1):
        if i % stride and i != deadline_rounds:
            continue
        elapsed, *sample = map(int, take(
            fr'USER ipc cycle={i} worker={worker} ack={i+1} elapsed_ns=(\d+) '
            r'pages=(\d+) heap=(\d+) data=(\d+) tables=(\d+)'))
        if elapsed <= last or elapsed < (i+1) * 50_000_000:
            raise ValueError('missing or shortened timeout cycle')
        last = elapsed
        if not i:
            active = sample
            if any(x <= y for x, y in zip(active, stable)):
                raise ValueError('expected a live child and materialized shared page')
        elif active != sample:
            raise ValueError('resource drift while rearming deadline')
    shortest, = take(fr'USER ipc joins={deadline_rounds + 1} worker={worker} status=12345 min_ns=(\d+)')
    if int(shortest) < 10_000_000:
        raise ValueError('worker join timed out early')
    take(f'MINIOS ARCEOS process exit pid={worker} status=70')
    wait(worker, 70)
    final = take(fr'USER ipc cycles={deadline_rounds} stale=0 tasks=1 pages=(\d+) heap=(\d+) data=(\d+) tables=(\d+)')
    if tuple(map(int, final)) != stable:
        raise ValueError('deadline test retained resources')
    take(f'MINIOS ARCEOS process exit pid={parent} status=0')
    take('MINIOS ARCEOS io-init stopped status=0')
    if next(events, None) is not None:
        raise ValueError('unexpected trailing ipc event')
    return dict(mode=mode, root=int(parent), children=len(children), baseline=baseline, rounds=8, stable=stable,
                deadline_rounds=deadline_rounds, active=active, elapsed_ns=last, min_join_ns=int(shortest))
