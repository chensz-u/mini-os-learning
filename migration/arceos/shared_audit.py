"""Exercise shared file mappings on a private disk with a single failed write."""
import argparse
import datetime
import json
import re
from pathlib import Path
import subprocess
import tempfile

from disk_shell import ROOT, build, digest, disk_directory, staged_apps, qemu
from disk_device import inject, unique_sector, verify_device_errors


def now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat()


def verify(text, phase, mode, sector):
    if re.search(r'panic|MINIOS ARCEOS .*fault |MINIOS ARCEOS exit writeback', text, re.I):
        raise AssertionError('unexpected guest fault')
    write = phase == 'write'
    verify_device_errors(text, 'write-once' if write else 'reopen', sector if write else None)
    launches = re.findall(r'^MINIOS ARCEOS process launch case=io-init pid=([1-9]\d*)$', text, re.M)
    if len(launches) != 1:
        raise AssertionError('missing or duplicate io-init')
    parent = launches[0]
    start = text.index(f'MINIOS ARCEOS process launch case=io-init pid={parent}')
    prefixes = ('USER shared', 'MINIOS ARCEOS disk error', 'MINIOS ARCEOS exec ',
                'MINIOS ARCEOS process fork', 'MINIOS ARCEOS process waited',
                'MINIOS ARCEOS process exit', 'MINIOS ARCEOS io-init stopped')
    rows = iter(line for line in text[start:].splitlines() if line.startswith(prefixes))

    def take(pattern):
        row = next(rows, None)
        m = re.fullmatch(pattern, row or '')
        if not m:
            raise AssertionError(f'{phase}: expected {pattern}, got {row}')
        return m.groups()

    def fork():
        child, = take(fr'MINIOS ARCEOS process fork parent={parent} child=([1-9]\d*) mode={mode}')
        if child == parent:
            raise AssertionError('fork reused live parent pid')
        return child

    def wait(pid, status):
        take(f'MINIOS ARCEOS process exit pid={pid} status={status}')
        take(f'MINIOS ARCEOS process waited parent={parent} child={pid} status={status}')

    result = dict(parent=int(parent))
    if write:
        take('USER shared alias value=A private=P readonly=-13 truncate=-16 gap=-12')
        take(f'MINIOS ARCEOS disk error op=write sector={sector} errno=-5')
        take('USER shared sync failure=-5 retry=0 value=A')
        take('USER shared cursor=Q fd-to-map=Q size=8198')
        child = fork()
        take(f'USER shared parent child={child} live=CX sync=ZC')
        take(f'USER shared child pid={child} seen=Z wrote=Y')
        wait(child, 43)
        take(f'USER shared joined pid={child} status=43 observed=Y')
        take('USER shared copyout=K closed=2 discard=D gap=-12')
        replaced = fork()
        if replaced == child:
            raise AssertionError('expected a fresh exec child')
        take(f'MINIOS ARCEOS exec rejected pid={replaced} error=-2')
        take(f'USER shared exec pid={replaced} retained=E rejected=-2')
        old, new = take(f'MINIOS ARCEOS exec committed pid={replaced} api=1008 '
                        r'old_root=(0x[0-9a-f]+) new_root=(0x[0-9a-f]+) argc=2 entry=0x[0-9a-f]+ sp=0x[0-9a-f]+')
        old, new = int(old, 16), int(new, 16)
        if not old or not new or old == new or (old | new) % 4096:
            raise AssertionError('invalid exec address space')
        take(f'USER shared replaced pid={replaced} bytes=ZQDE')
        wait(replaced, 44)
        take(f'USER shared exec-wait pid={replaced} status=44')
        before, after = take(r'USER shared rollback eof=-5 resident=00 '
                             r'before=(\[[1-9]\d*(?:, [1-9]\d*){3}\]) after=(\[[1-9]\d*(?:, [1-9]\d*){3}\])')
        if before != after:
            raise AssertionError('failed shared copy left resources behind')
        result['rollback'] = json.loads(before)
        baseline, = take(r'USER shared baseline values=(\[[1-9]\d*(?:, [1-9]\d*){5}\])')
        for index in range(1, 9):
            take(f'USER shared restored round={index} values=' + re.escape(baseline))
        take('USER shared committed first=ZQDEU middle=Y tail=XK size=8198')
        result.update(child=int(child), replaced=int(replaced), baseline=json.loads(baseline), rounds=8)
    else:
        take('USER shared reboot first=ZQDEU middle=Y tail=XK size=8198 padding=0')
    take(f'MINIOS ARCEOS process exit pid={parent} status=0')
    take('MINIOS ARCEOS io-init stopped status=0')
    if next(rows, None) is not None:
        raise AssertionError('unexpected extra guest event')
    return result


def run(eager):
    out = ROOT / 'build/arceos'
    out.mkdir(parents=True, exist_ok=True)
    mode = 'eager' if eager else 'cow'
    features = 'disk-io-audit' + (',eager-fork' if eager else '')
    report = dict(started_utc=now(), fork_mode=mode, runs=[], status='failed')
    prefix = 'shared-' + mode
    try:
        target, packer = build(features, out / (prefix + '-build.log'))
        kernel = out / 'arceos_riscv64-qemu-virt.bin'
        report.update(binary_sha256=digest(kernel), elf_sha256=digest(kernel.with_suffix('.elf')))
        with tempfile.TemporaryDirectory(prefix='shared-', dir=disk_directory(out)) as temp:
            directory = Path(temp)
            image = directory / 'test.img'
            sample = bytes([127]) + b'ELF' + b'a' * 4092 + b'b' * 4096 + b'ending'
            with staged_apps(target, directory, (), 'map_shared') as bundle:
                (bundle / 'sample').write_bytes(sample)
                report['user_sha256'] = digest(bundle / 'io-init')
                subprocess.run([packer, image, bundle], check=True)
            sector = unique_sector(image.read_bytes(), sample[:512])
            report['sector'] = sector
            for phase in ('write', 'reboot'):
                argv = qemu(kernel, image)
                if phase == 'write':
                    report['rule'] = inject(argv, directory / 'fault.conf', 'write_aio', sector, once=True)
                serial = out / (prefix + '-' + phase + '.log')
                record = dict(phase=phase, command=argv, before=digest(image))
                if phase == 'reboot' and record['before'] != report['runs'][0]['after']:
                    raise AssertionError('unexpected disk change before reboot')
                report['runs'].append(record)
                with serial.open('wb') as log:
                    record['qemu_exit'] = subprocess.run(argv, stdin=subprocess.DEVNULL, stdout=log,
                                                         stderr=subprocess.STDOUT, timeout=150).returncode
                record.update(serial_sha256=digest(serial), after=digest(image))
                if record['qemu_exit']:
                    raise AssertionError(f'QEMU failed; see {serial}')
                text = serial.read_text(errors='replace')
                record['verified'] = verify(text, phase, mode, sector)
                record['offline'] = subprocess.check_output([packer, image, '--check'], text=True).strip()
            report['status'] = 'passed'
            print(f'Shared mapping: {mode} write and reboot verified')
    finally:
        report['ended_utc'] = now()
        (out / (prefix + '-result.json')).write_text(json.dumps(report, indent=2))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--eager-fork', action='store_true')
    run(parser.parse_args().eager_fork)
