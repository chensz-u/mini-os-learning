"""Real power-cut boundaries on a private QEMU disk; the kernel has no test switches."""
import hashlib
import shutil
import struct
import subprocess

from disk_shell import PROGRAMS, counters, qemu
from journal_crash import interrupt_write
from shell import digest
from shell_session import session

BLOCK = 512
HOME = 4096
PAYLOAD = 20
BITMAP = HOME + 1026
PROGRAMS_AFTER = {**PROGRAMS, 'cat /lesson/note': ('cat: open failed=-2', [1])}


def read_sector(image, sector):
    with image.open('rb') as src:
        src.seek(sector * BLOCK)
        return src.read(BLOCK)


def home_digest(image):
    with image.open('rb') as src:
        src.seek(HOME * BLOCK)
        return hashlib.sha256(src.read()).hexdigest()


def pending(image):
    header = read_sector(image, 1)
    if header == bytes(BLOCK):
        return {}
    count = struct.unpack_from('<I', header, 8)[0]
    if header[:8] != b'MINIRDO1' or not 1 <= count <= 2304:
        raise AssertionError('missing or malformed committed journal header')
    with image.open('rb') as src:
        src.seek(2 * BLOCK)
        targets = struct.unpack(f'<{count}I', src.read(4 * count))
    if len(set(targets)) != count or any(t and not HOME < t < HOME + 65536 for t in targets):
        raise AssertionError('duplicate or invalid redo destinations')
    return {target: PAYLOAD + i for i, target in enumerate(targets)}


def require_replay(text, expected):
    lines = [line for line in text.splitlines() if line.startswith('MINIOS ARCEOS journal')]
    if lines != [f'MINIOS ARCEOS journal v=1 replayed={expected}']:
        raise AssertionError(f'incorrect journal recovery count: {lines}')
    if lines[0] not in text.split('MINIOS ARCEOS mounted easy-fs', 1)[0]:
        raise AssertionError('journal must recover before the filesystem is published')
    if 'MINIOS ARCEOS disk error' in text or 'MINIOS ARCEOS disk state=' in text:
        raise AssertionError('unexpected device failure during recovery')


def require_rejection(text, errno):
    expected = f'MINIOS ARCEOS boot failed stage=mount errno={errno}'
    failed = [line for line in text.splitlines() if line.startswith('MINIOS ARCEOS boot failed')]
    if failed != [expected] or not text.rstrip().endswith(expected) or any(
            word in text for word in ('PANIC', 'panicked at', 'Unhandled trap', 'mounted easy-fs',
                                      'process launch', 'mini-os>', 'shell stopped')):
        raise AssertionError('rejected disk reached userspace or produced wrong mount error')


def check_recovery(binary, image, packer, out, report):
    runs = report['runs']

    def cut(name, sector, commands):
        serial = out / f'journal-{name}.log'
        events = out / f'journal-{name}-qmp.log'
        run = dict(name=name, sector=sector, inputs=commands)
        runs.append(run)
        run.update(interrupt_write(qemu(binary, image, journal=True), image,
                                   sector, commands, serial, events))
        text = serial.read_text(errors='replace')
        if any(word in text for word in ('PANIC', 'panicked at', 'Unhandled trap',
                                         'shell stopped', 'boot failed', 'user trap')):
            raise AssertionError(f'{name}: unrelated guest failure')
        if commands:
            require_replay(text, 0)
            if text.count('mini-os> ') != 1 or text.count('mini-os> ' + commands[0] + '\n') != 1:
                raise AssertionError(f'{name}: failed to reach exactly the intended command')
            if '[shell] stage=' in text:
                raise AssertionError(f'{name}: unexpected command completion before cut')
        elif 'mini-os> ' in text or 'process launch' in text:
            raise AssertionError('recovery interruption was too late')
        entries = pending(image)
        run['redo'] = entries
        print(f'{name}: paused at sector {sector}, pending={len(entries)}', flush=True)
        return entries

    def boot(name, commands, *, readonly=False, reject=None, volume=image):
        command = qemu(binary, volume, journal=True, read_only=readonly)
        serial = out / f'journal-{name}.log'
        run = dict(name=name, command=command, commands=commands, before_sha256=digest(volume))
        runs.append(run)
        count = len(pending(volume))
        with serial.open('wb') as log:
            try:
                text = session(command, log, commands)
                run['qemu_exit'] = 0
            finally:
                log.flush()
                run.update(serial_sha256=digest(serial), after_sha256=digest(volume))
        if (readonly or reject) and run['before_sha256'] != run['after_sha256']:
            raise AssertionError(f'{name}: non-writing boot modified the disk')
        if reject is not None:
            require_rejection(text, reject)
            run['rejected_errno'] = reject
            return
        require_replay(text, count)
        run['replayed'] = count
        run['df'] = counters(text, commands, report['apps'], PROGRAMS_AFTER)
        run['offline'] = subprocess.check_output([packer, volume, '--check'], text=True).strip()
        if pending(volume) or digest(volume) != run['after_sha256']:
            raise AssertionError(f'{name}: volume not clean after restart')
        print(f'{name}: replayed={count}, {run["offline"]}', flush=True)
        return run['df']

    old = home_digest(image)
    mkdir = ['mkdir lesson']
    if cut('precommit', 1, mkdir) or home_digest(image) != old:
        raise AssertionError('home sectors changed before the commit marker')
    baseline, = boot('old', ['ls /lesson', 'df', 'shutdown'], readonly=True)

    entries = cut('checkpoint', BITMAP, mkdir)
    if BITMAP not in entries:
        raise AssertionError('missing bitmap in the interrupted mkdir')
    check = subprocess.run([packer, image, '--check'], text=True, capture_output=True)
    if check.returncode != 1 or 'journal needs recovery' not in check.stderr or digest(image) != runs[-1]['after_sha256']:
        raise AssertionError('offline check did not reject the pending transaction read-only')
    boot('dirty-ro', [], readonly=True, reject=-30)
    damaged = image.with_name('damaged.img')
    shutil.copyfile(image, damaged)
    with damaged.open('r+b') as f:
        f.seek(entries[BITMAP] * BLOCK)
        first = f.read(1)[0]
        f.seek(-1, 1)
        f.write(bytes([first ^ 1]))
    boot('bad-payload', [], reject=-5, volume=damaged)
    if cut('replay', BITMAP, []) != entries:
        raise AssertionError('interrupted replay lost the original commit')
    created, = boot('new', ['cd lesson', 'pwd', 'sum 19 23 > note', 'cat note', 'df', 'shutdown'])
    if created[4] != baseline[4] - 2 or created[6] != baseline[6] + 7 or created[1] >= baseline[1]:
        raise AssertionError('unexpected resources after directory and note creation')

    # stdout holds the file open across unlink. Interrupt after publication,
    # before the last-reference drop can run in the issuing process.
    orphan = cut('orphan', 0, ['rm lesson/note >> lesson/note'])
    if 0 not in orphan or not any(read_sector(image, orphan[0])[8:8+2*129]):
        raise AssertionError('detached inode missing from the committed descriptor')
    reclaimed, = boot('reclaim', ['cat /lesson/note', 'rmdir lesson', 'df', 'shutdown'])
    clean, = boot('clean', ['ls /lesson', 'df', 'shutdown'], readonly=True)
    if not baseline == reclaimed == clean:
        raise AssertionError('bitmap, file or logical quota counters did not return to baseline')
    print('directory, file, orphan and quota counters restored', flush=True)
