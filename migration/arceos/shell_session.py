"""Drive the real MiniOS user Shell over the QEMU serial port."""
import os
import re
import selectors
import subprocess
import time


def interactive(command, terminal):
    """Forward prompts immediately, retaining only the end of the serial stream."""
    tail = b''
    with subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, bufsize=0) as child:
        try:
            while chunk := child.stdout.read(65536):
                terminal.write(chunk)
                terminal.flush()
                tail = (tail + chunk)[-4096:]
            status = child.wait()
        finally:
            if child.poll() is None:
                child.kill()
                child.wait()
    if status:
        raise subprocess.CalledProcessError(status, command)
    if tail.rstrip(b'\r\n').splitlines()[-1:] != [b'MINIOS ARCEOS shell stopped status=0']:
        raise RuntimeError('QEMU exited without a clean MiniOS Shell shutdown')


def session(command, log, commands, timeout=60):
    """Send each command after its own prompt, preserve all raw serial output."""
    return exchange(command, log, [(b'mini-os> ', cmd.encode() + b'\n') for cmd in commands], timeout)


def exchange(command, log, steps, timeout, *, before_send=None):
    """Send each byte payload once its preceding guest marker arrives."""
    result = bytearray()
    offset = 0
    sent = 0
    deadline = time.monotonic() + timeout
    with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          stderr=subprocess.STDOUT, bufsize=0) as child:
        try:
            with selectors.DefaultSelector() as selector:
                selector.register(child.stdout, selectors.EVENT_READ)
                while True:
                    remaining = deadline - time.monotonic()
                    if remaining <= 0 or not selector.select(remaining):
                        raise TimeoutError(f'serial exchange timed out after {sent}/{len(steps)} inputs')
                    chunk = os.read(child.stdout.fileno(), 65536)
                    if not chunk:
                        break
                    log.write(chunk)
                    log.flush()
                    result.extend(chunk)
                    while sent < len(steps):
                        marker, payload = steps[sent]
                        at = result.find(marker, offset)
                        if at < 0:
                            break
                        offset = at + len(marker)
                        if before_send is not None:
                            before_send()
                        child.stdin.write(payload)
                        sent += 1
            status = child.wait(timeout=max(0.1, deadline - time.monotonic()))
        finally:
            if child.poll() is None:
                child.kill()
                child.wait()
    if sent != len(steps) or status != 0:
        raise AssertionError(f'serial exchange sent {sent}/{len(steps)} inputs, QEMU exit {status}')
    return bytes(result).decode('utf-8', errors='replace').replace('\r', '')


RELAY_REPORT = 'vmstat relay rounds=32 phase=64 sum=11440 released=1'
SHARE_REPORT = 'vmstat share initial=41 shared=42 private=41 second=7 resident=10/11 released=3'


PROGRAMS = {
    'vmstat share': (SHARE_REPORT, [0]),
    'vmstat relay': (RELAY_REPORT, [0]),
    'vmstat wait 40': (None, [0]),
    'vmstat wait 0': ('vmstat wait: -22 (EINVAL)', [1]),
    'vmstat wait 5001': ('vmstat wait: -22 (EINVAL)', [1]),
    'sum 19 23': ('sum=42', [0]),
    'sum -5 8 | upper': ('SUM=3', [0, 0]),
    'sum 19 23 | upper | wc': ('bytes=7 lines=1', [0, 0, 0]),
    'hello': ('USER hello sum=30', [7]),
    'cowdemo': ('USER cowdemo isolation=both-directions exit=31 released=3', [0]),
    'heapdemo': ('USER heapdemo lazy=4 zero=4 isolated=1 shrink=4 regrow-zero=4 bounds=4', [0]),
    'vmstat': (None, [0]),
    'vmstat map': ('vmstat map source=anon first=0 private=255 reload=0 resident=0/1/0/1 released=1', [0]),
    'missing-program': ('[shell] exec failed=-2 (ENOENT)', [127]),
}


def verify(text, commands, programs=PROGRAMS, *, sync_error=None, exec_errors=None):
    if any(word in text for word in ('USER PANIC', 'KERNEL PANIC', 'panicked at', 'Unhandled trap')):
        raise AssertionError('unexpected panic or kernel trap')
    sections = text.split('mini-os> ')
    if len(sections) != len(commands) + 1 or '[shell] user mode ready' not in sections[0]:
        raise AssertionError('missing Shell startup or unexpected prompt count')
    roots = re.findall(r'^MINIOS ARCEOS process launch case=shell pid=([1-9]\d*)$', sections[0], re.M)
    if len(roots) != 1:
        raise AssertionError('missing initial Shell process')
    root = roots[0]
    seen = {root}
    for cmd, section in zip(commands, sections[1:]):
        first, _, tail = section.partition('\n')
        if first != cmd:
            raise AssertionError(f'{cmd}: command echo {first!r}')
        if cmd == 'help' and 'help history shutdown;' not in tail:
            raise AssertionError('help output missing')
        if cmd in programs:
            expected, statuses = programs[cmd]
            if cmd == 'vmstat wait 40':
                reports = [line for line in tail.splitlines() if line.startswith('vmstat wait ')]
                timed = re.fullmatch(
                    r'vmstat wait ms=40 elapsed_ns=([1-9]\d*) result=-110 \(ETIMEDOUT\) stale=0 released=1',
                    reports[0]) if len(reports) == 1 else None
                if not timed or int(timed[1]) < 40_000_000:
                    raise AssertionError(f'{cmd}: missing, duplicate or early timeout: {reports}')
                expected = reports[0]
            if expected and tail.splitlines().count(expected) != 1:
                raise AssertionError(f'{cmd}: incorrect program output')
            stages = re.findall(r'^\[shell\] stage=(\d+) child=(\d+) exit=(-?\d+)$', tail, re.M)
            if [(int(i), int(s)) for i, _, s in stages] != list(enumerate(statuses)):
                raise AssertionError(f'{cmd}: stage outcomes {stages}')
            for stage, pid, status in stages:
                if pid in seen or int(pid) <= 0:
                    raise AssertionError(f'{cmd}: child identity {pid} reused')
                seen.add(pid)
                fork = f'MINIOS ARCEOS process fork parent={root} child={pid} mode=cow'
                finished = f'MINIOS ARCEOS process exit pid={pid} status={status}'
                waited = f'MINIOS ARCEOS process waited parent={root} child={pid} status={status}'
                error = -2 if cmd == 'missing-program' else (exec_errors or {}).get(cmd)
                if error is not None:
                    exec_record = f'MINIOS ARCEOS exec rejected pid={pid} error={error}'
                    if f'MINIOS ARCEOS exec committed pid={pid} ' in tail:
                        raise AssertionError(f'{cmd}: rejected exec also committed')
                else:
                    executed = re.findall(rf'^MINIOS ARCEOS exec committed pid={pid} api=1008 old_root=0x[0-9a-f]+ new_root=0x[0-9a-f]+ argc=[1-9]\d* entry=0x[0-9a-f]+ sp=0x[0-9a-f]+$', tail, re.M)
                    if len(executed) != 1:
                        raise AssertionError(f'{cmd}: missing exec for child {pid}')
                    exec_record = executed[0]
                events = [fork, exec_record, finished, waited, f'[shell] stage={stage} child={pid} exit={status}']
                code = {'vmstat share': 42, 'vmstat relay': 64, 'vmstat wait 40': 71}.get(cmd)
                if code is not None:
                    writers = re.findall(rf'^MINIOS ARCEOS process fork parent={pid} child=([1-9]\d*) mode=cow$', tail, re.M)
                    if len(writers) != 1 or writers[0] in seen:
                        raise AssertionError(f'{cmd}: expected one new writer')
                    writer = writers[0]
                    seen.add(writer)
                    events[2:2] = [
                        f'MINIOS ARCEOS process fork parent={pid} child={writer} mode=cow',
                        f'MINIOS ARCEOS process exit pid={writer} status={code}',
                        f'MINIOS ARCEOS process waited parent={pid} child={writer} status={code}',
                        expected,
                    ]
                lines = tail.splitlines()
                if any(lines.count(event) != 1 for event in events):
                    raise AssertionError(f'{cmd}: incomplete lifecycle for {pid}')
                order = [lines.index(event) for event in events]
                if order != sorted(order):
                    raise AssertionError(f'{cmd}: out-of-order lifecycle for {pid}')
            if cmd == 'vmstat':
                pages = re.findall(r'^vmstat v1: physical=(\d+) data=(\d+) tables=(\d+) peak=(\d+)$', tail, re.M)
                if len(pages) != 1:
                    raise AssertionError('vmstat: missing physical frame report')
                total, data, tables, peak = map(int, pages[0])
                if not (total == data + tables and data and tables and peak >= total):
                    raise AssertionError('vmstat: inconsistent counters')
                if not re.search(r'^events: global_copies=\d+ unique_reuses=\d+ lazy=\d+ process_copies=\d+ process_lazy=\d+ mode=0$', tail, re.M):
                    raise AssertionError('vmstat: missing default COW mode')
        if cmd == 'shutdown':
            stopped = ('MINIOS ARCEOS boot failed stage=sync errno=-5' if sync_error else
                       'MINIOS ARCEOS shell stopped status=0')
            exit_line = f'MINIOS ARCEOS process exit pid={root} status=0'
            terminal = [line for line in text.splitlines() if line.startswith(
                ('MINIOS ARCEOS shell stopped', 'MINIOS ARCEOS boot failed',
                 f'MINIOS ARCEOS process exit pid={root} '))]
            expected = [exit_line, sync_error, stopped] if sync_error else [exit_line, stopped]
            if terminal != [exit_line, stopped] or tail.rstrip('\n').splitlines() != expected:
                raise AssertionError(f'unexpected Shell shutdown: {tail!r}')
