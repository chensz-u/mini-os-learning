"""Verify the guest's VirtIO read, writeback and access-mode contracts on disposable disks."""
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

from shell import digest
from shell_session import session, verify


WRITE = {
    'sum 37 4 > output': (None, [0]),
    'mkdir empty': ('mkdir: created empty', [0]),
    'sum 314159 271828 > note.txt': (None, [0]),
    'cat note.txt': ('sum=585987', [0]),
}
DENIED = '[shell] output open failed=-30 (EROFS)'
READ_ONLY = {
    'mkdir blocked': ('mkdir: blocked: -30 (EROFS)', [1]),
    'rmdir empty': ('rmdir: empty: -30 (EROFS)', [1]),
    'writefile note.txt bad': ('writefile: open failed=-30', [1]),
    'sum 1 2 > new': (DENIED, []),
    'sum 1 2 >> note.txt': (DENIED, []),
    'rm note.txt': ('rm: note.txt: -30 (EROFS)', [1]),
    'cat note.txt': ('sum=585987', [0]),
    'cat note.txt | upper | wc': ('bytes=11 lines=1', [0, 0, 0]),
}


READ = {
    'cat note.txt': ('cat: read failed=-5', [1]),
    'sum 1 2': ('sum=3', [0]),
    'cat ./note.txt': ('sum=585987', [0]),
}
EXEC = {
    'sum 1 2': ('[shell] exec failed=-5 (EIO)', [127]),
    'cat note.txt': ('sum=585987', [0]),
    'sum 3 4': ('sum=7', [0]),
}


WRITE_ERROR = {'cat note.txt >> output': ('cat: write failed=-5', [1])}
REOPEN = {'cat output': ('sum=41', [0])}
ABORT = {
    'rm hello': ('rm: hello: -5 (EIO)', [1]),
    'sum 1 2': ('[shell] exec failed=-5 (EIO)', [127]),
}


def unique_sector(image, data):
    """Locate a whole sector by content, without assuming a packer's inode order."""
    for i in range(0, len(data) - 511, 512):
        block = data[i:i+512]
        if not block.strip(b'\0'):
            continue
        pos = image.find(block)
        if pos >= 0 and pos % 512 == 0 and image.find(block, pos + 1) == -1:
            return pos // 512
    raise ValueError('no unique sector in test image for the requested payload')


def error_rule(event, sector=None, *, once=False):
    rule = f'[inject-error]\nevent = "{event}"\nerrno = "5"\nimmediately = "on"\n'
    # The event arms the rule. A later read of the same sector must not
    # consume a write failure during a cache refill (blkdebug since 4.1).
    operation = {'read_aio': 'read', 'write_aio': 'write', 'flush_to_disk': 'flush'}[event]
    rule += f'iotype = "{operation}"\n'
    if sector is not None:
        rule += f'sector = "{sector}"\n'
    if once:
        rule += 'once = "on"\n'
    return rule


def inject(command, config, event, sector=None, *, once=False, stop=False, extra_rules=''):
    rule = error_rule(event, sector, once=once) + extra_rules
    config.write_text(rule)
    drive = command.index('-drive') + 1
    command[drive] = command[drive].replace('file=', f'file=blkdebug:{config}:')
    # Keep an explicit drive policy (notably the journal's writethrough).
    if ',cache=' not in command[drive]:
        command[drive] += ',cache=writeback'
    command[drive] += ',werror=stop' if stop else ',werror=report'
    command[drive] += ',rerror=report'
    return rule


def verify_device_errors(text, case, sector):
    events = [line for line in text.splitlines() if line.startswith('MINIOS ARCEOS disk error')]
    aborted = text.splitlines().count('MINIOS ARCEOS disk state=aborted')
    if aborted != int(case == 'abort'):
        raise AssertionError(f'{case}: unexpected aborted mount count {aborted}')
    if case == 'abort':
        # Victim selection belongs to the cache, not the test fixture.
        match = re.fullmatch(r'MINIOS ARCEOS disk error op=write sector=(\d+) errno=-5',
                             events[0] if len(events) == 1 else '')
        if not match or int(match[1]) >= 65536:
            raise AssertionError(f'{case}: missing failed eviction {events}')
        return 'MINIOS ARCEOS disk state=aborted'
    expected = []
    if case == 'flush-error':
        expected = ['MINIOS ARCEOS disk error op=flush errno=-5']
    elif sector is not None:
        op = 'write' if case in ('write-once', 'write-error') else 'read'
        expected = [f'MINIOS ARCEOS disk error op={op} sector={sector} errno=-5']
        if case == 'write-error':
            expected *= 2  # initial append and the explicit shutdown barrier
    if events != expected:
        raise AssertionError(f'{case}: device failures {events}, expected {expected}')
    if case in ('flush-error', 'write-error'):
        return expected[-1]
    return None


def check_device(binary, image, out, qemu, results, app_dir, packer):
    # All cases run on copies. Keep the successful writeback as a cold-boot
    # fixture, and keep the single-failure disk only for its explicit reboot.
    with tempfile.TemporaryDirectory(prefix='minios-device-') as tmp:
        fixture = Path(tmp) / 'fixture.img'
        disk = Path(tmp) / 'check.img'
        initial_allocation = None
        recovered_image = None
        for case, programs in [
            ('writeback', WRITE), ('read-only', READ_ONLY), ('read-error', READ),
            ('exec-error', EXEC), ('mount-error', None), ('boot-read-error', None),
            ('write-once', WRITE_ERROR), ('reopen', REOPEN), ('write-error', WRITE_ERROR),
            ('abort', ABORT), ('flush-error', WRITE),
        ]:
            if case != 'reopen':
                shutil.copyfile(image if case in ('writeback', 'flush-error') else fixture, disk)
            command = qemu(binary, disk, read_only=case == 'read-only')
            commands = [*programs, 'shutdown'] if programs else []
            serial = out / f'disk-shell-{case}.log'
            result = dict(case=case, command=command, commands=commands,
                          before_sha256=digest(disk), passed=False)
            results.append(result)
            config = Path(tmp) / 'fault.conf'
            sector = None
            if case == 'flush-error':
                result['blkdebug'] = inject(command, config, 'flush_to_disk')
            elif case == 'abort':
                # Removing a multi-block program forces dirty eviction mid-clear.
                result['blkdebug'] = inject(command, config, 'write_aio', once=True)
            elif case in ('write-once', 'write-error'):
                sector = unique_sector(disk.read_bytes(), b'sum=41\n'.ljust(512, b'\0'))
                result['blkdebug'] = inject(command, config, 'write_aio', sector, once=case == 'write-once')
            elif case == 'mount-error':
                sector = 0
                result['blkdebug'] = inject(command, config, 'read_aio', sector)
            elif case in ('read-error', 'exec-error', 'boot-read-error'):
                if case == 'read-error':
                    data = b'sum=585987\n'.ljust(512, b'\0')
                else:
                    data = (app_dir / ('sum' if case == 'exec-error' else 'shell')).read_bytes()
                sector = unique_sector(disk.read_bytes(), data)
                result['blkdebug'] = inject(command, config, 'read_aio', sector, once=True)
            with serial.open('wb') as log:
                try:
                    text = session(command, log, commands, timeout=60 if commands else 15)
                    result['qemu_exit'] = 0  # session rejects a non-zero exit.
                finally:
                    log.flush()
                    result.update(serial_sha256=digest(serial), after_sha256=digest(disk))
            sync_error = verify_device_errors(text, case, sector)
            if programs:
                verify(text, commands, programs, sync_error=sync_error,
                       exec_errors={'sum 1 2': -5} if case in ('exec-error', 'abort') else None)
            else:
                check_rejected_boot(text, 'mount' if case == 'mount-error' else 'read')
            if 'MINIOS ARCEOS user trap ' in text:
                raise AssertionError(f'{case}: unexpected user exception')
            changed = result['before_sha256'] != result['after_sha256']
            if case in ('read-only', 'read-error', 'exec-error', 'mount-error', 'boot-read-error', 'reopen') and changed:
                raise AssertionError(f'{case}: read operations changed the disk')
            if case in ('writeback', 'write-once'):
                if not changed:
                    raise AssertionError(f'{case}: successful sync did not change the disk')
                # The short append fits in the existing block. Check the bitmaps
                # and block owners before any subsequent kernel can mount it.
                result['offline'] = subprocess.check_output([packer, disk, '--check'], text=True).strip()
                if digest(disk) != result['after_sha256']:
                    raise AssertionError(f'{case}: offline check changed the disk')
                if case == 'writeback':
                    initial_allocation = result['offline']
                    shutil.copyfile(disk, fixture)
                else:
                    if not initial_allocation or result['offline'] != initial_allocation:
                        raise AssertionError('in-block append changed inode or block allocation')
                    recovered_image = result['after_sha256']
            if case == 'read-only':
                for cmd, section in zip(commands, text.split('mini-os> ')[1:]):
                    if cmd.startswith('sum ') and 'MINIOS ARCEOS process fork ' in section:
                        raise AssertionError(f'{cmd}: started a child despite failed redirection')
            if case == 'reopen':
                if result['before_sha256'] != recovered_image:
                    raise AssertionError('cold boot did not use the checked recovery image')
                check_reopened_data(text)
            result['passed'] = True
            print(f'device {case}: passed', flush=True)


def check_rejected_boot(text, stage):
    expected = f'MINIOS ARCEOS boot failed stage={stage} errno=-5'
    diagnostics = [line for line in text.splitlines() if line.startswith('MINIOS ARCEOS boot failed')]
    if (diagnostics != [expected] or not text.rstrip('\n').endswith(expected)
            or any(value in text for value in ('PANIC', 'panicked at', 'Unhandled trap',
                                                'process launch', 'mini-os> ', 'shell stopped'))):
        raise AssertionError(f'{stage}: failed disk read reached userspace or lacked a clean diagnosis')


def check_reopened_data(text):
    section = text.split('mini-os> cat output\n')[-1].split('mini-os> ')[0]
    if ('\n' + section).count('\nsum=41\nsum=585987\n') != 1 or section.count('sum=') != 2:
        raise AssertionError('shutdown must flush the pending append exactly once')
