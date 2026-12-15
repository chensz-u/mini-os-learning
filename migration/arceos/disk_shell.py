"""Boot the original MiniOS Shell from a dedicated easy-fs disk on ArceOS."""
import argparse
from contextlib import contextmanager
import datetime
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys
import tempfile

from firmware import FIRMWARE, FIRMWARE_SHA256
from shell import ROOT, digest
from shell_session import RELAY_REPORT, SHARE_REPORT, interactive, session, verify
from boot_failures import check_boot_failures
from disk_device import check_device

# Keep the two kernels' normal on-disk application catalogs identical.
sys.path.insert(0, str(ROOT))
from scripts.build import NORMAL_FILE_PROGRAMS as APPS
PROGRAMS = {
    'df': ('open deleted: files=0 descriptions=0 file_fds=0', [0]),
    'mkdir lesson': ('mkdir: created lesson', [0]),
    'pwd': ('/lesson', [0]),
    'sync note': ('[shell] synced note', []),
    'sync missing': ('[shell] sync: missing: -2 (ENOENT)', []),
    'sync': ('[shell] usage: sync FILE', []),
    'sum 19 23 > note': (None, [0]),
    'cat note | upper | wc': ('bytes=7 lines=1', [0, 0, 0]),
    'ls': ('note 7', [0]),
    'cat note': ('sum=42', [0]),
    'writefile --map note 4 84': ('[writefile] mapped note offset=4 bytes=2', [0]),
    'writefile --map note 6 ab': ('writefile: mapped update failed=-22 (EINVAL)', [1]),
    'cat ./note': ('sum=84', [0]),
    'writefile --map note 4 42': ('[writefile] mapped note offset=4 bytes=2', [0]),
    'cat --map note | wc': ('bytes=7 lines=1', [0, 0]),
    'cat --map note.txt | wc': ('bytes=0 lines=0', [0, 0]),
    'cat --map hello | wc': (None, [0, 0]),
    'vmstat share': (SHARE_REPORT, [0]),
    'vmstat relay': (RELAY_REPORT, [0]),
    'vmstat wait 40': (None, [0]),
    'vmstat map note': ('vmstat map source=file first=115 private=140 reload=115 resident=0/1/0/1 released=1', [0]),
    'vmstat map note.txt': ('vmstat map: empty file', [1]),
    'rm note': ('rm: removed note', [0]),
    'rmdir lesson': ('rmdir: removed lesson', [0]),
    'ls /lesson': ('ls: /lesson: -2 (ENOENT)', [1]),
    'ls /': ('note.txt 0', [0]),
    'ps': ('PID PPID STATE NAME', [0]),
    'free': (None, [0]),
    'badsys': ('USER badsys unknown=-38 invalid=-14 overflow=-14', [0]),
    'fscheck': ('USER fscheck missing=-2 badfd=-9 pointer=-14 mode=-9', [0]),
    'capacity': ('USER capacity tasks=8 fork=-11 reaped=6 reuse=ok fds=13 exhausted=-24 reuse=ok console=-22', [0]),
    'lifecycle': ('USER parent status=23 rounds=6', [0]),
    'hello': ('USER hello sum=30', [7]),
    'exec_child': ('USER exec child exit=23', [23]),
    'isolate_a': ('USER isolate_a value=111', [0]),
    'isolate_b': ('USER isolate_b value=222', [0]),
    'peer': ('USER peer complete', [0]),
    'fault': (None, [-11]),
    'breakpoint': (None, [-11]),
    'sum 1 2': ('sum=3', [0]),
}
BOOTS = (
    ['df', 'mkdir lesson', 'cd lesson', 'pwd', 'sum 19 23 > note', 'vmstat map note',
     'cat --map note | wc', 'cat note | upper | wc', 'writefile --map note 4 84',
     'writefile --map note 6 ab', 'cat ./note', 'writefile --map note 4 42',
     'sync note', 'sync missing', 'sync', 'ls', 'df', 'shutdown'],
    ['cd lesson', 'pwd', 'cat note', 'ls', 'df', 'rm note', 'cd /', 'rmdir lesson', 'df', 'shutdown'],
    ['ls /lesson', 'df', 'ls /', 'vmstat share', 'vmstat relay', 'vmstat wait 40', 'vmstat map note.txt', 'cat --map note.txt | wc',
     'cat --map hello | wc', 'ps', 'free', 'badsys', 'fscheck', 'capacity', 'lifecycle',
     'hello', 'exec_child', 'isolate_a', 'isolate_b', 'peer', 'fault', 'breakpoint', 'sum 1 2', 'shutdown'],
)


def ordinary_command(cmd, section, root, seeded):
    lines = section.splitlines()
    if cmd == 'ls /':
        entries = re.findall(r'^([\w.-]+) (\d+)$', section, re.M)
        expected = {name: info['size'] for name, info in seeded.items()}
        expected['note.txt'] = 0
        if len(entries) != len(expected) or {name: int(size) for name, size in entries} != expected:
            raise ValueError('root directory does not match the seeded app catalog')
    elif cmd == 'cat --map hello | wc':
        matched = re.findall(r'^bytes=(\d+) lines=(\d+)$', section, re.M)
        if len(matched) != 1 or int(matched[0][0]) != seeded['hello']['size']:
            raise ValueError('mapped ELF output differs from the packed file length')
    elif cmd == 'ps':
        pid = re.search(r'^\[shell\] stage=0 child=(\d+) exit=0$', section, re.M)[1]
        rows = re.findall(r'^(\d+) (\d+) (ready|running|waiting|zombie) (\S+)$', section, re.M)
        if len(rows) != 2 or (pid, root, 'running', 'ps') not in rows or not any(
                p == root and pp == '0' and state in ('ready','waiting') and name == 'shell'
                for p, pp, state, name in rows):
            raise ValueError(f'ps process name or scheduling state: {rows}')
    elif cmd == 'free':
        reports = re.findall(r'^heap total=(\d+) used=(\d+) free=(\d+) frames=(\d+) max_tasks=8$', section, re.M)
        if len(reports) != 1:
            raise ValueError('free: missing allocator report')
        total, used, free, frames = map(int, reports[0])
        if total != used + free or not (used and frames):
            raise ValueError('free: inconsistent allocator report')
    elif cmd == 'fscheck':
        expected = ('USER info buffers=-14 bounds=-22 directory=ok tasks=ok memory=ok console=-22',
                    'USER zero-read badfd=-9 closed=-9 mode=-9 stdin=0 file=0 offset=ok bounds=-22 buffer=-14')
        if any(lines.count(line) != 1 for line in expected):
            raise ValueError('fscheck: incomplete buffer or zero-length I/O evidence')
    elif cmd == 'lifecycle':
        if lines.count('USER exec child exit=23') != 6:
            raise ValueError('lifecycle: missing nested exec or exit')
    elif cmd in ('fault','breakpoint'):
        cause = 2 if cmd == 'fault' else 3
        pid = re.search(r'^\[shell\] stage=0 child=(\d+) exit=-11$', section, re.M)[1]
        if len(re.findall(rf'^MINIOS ARCEOS user trap pid={pid} cause={cause} pc=0x[0-9a-f]+ value=0x[0-9a-f]+ status=-11$', section, re.M)) != 1:
            raise ValueError(f'{cmd}: wrong exception or child')


def counters(serial, commands, seeded, programs=PROGRAMS):
    if serial.split('mini-os> ')[0].splitlines().count('MINIOS ARCEOS mounted easy-fs blocks=65536 size=512') != 1:
        raise ValueError('missing disk mount')
    verify(serial, commands, programs)
    reports = []
    root = re.search(r'^MINIOS ARCEOS process launch case=shell pid=(\d+)$', serial, re.M)[1]
    if sum(line.startswith('MINIOS ARCEOS user trap ') for line in serial.splitlines()) != sum(cmd in ('fault', 'breakpoint') for cmd in commands):
        raise ValueError('unexpected user exception count')
    for cmd, section in zip(commands, serial.split('mini-os> ')[1:]):
        ordinary_command(cmd, section, root, seeded)
        if cmd == 'df':
            fields = (r'^physical bitmap: block_size=512 total_blocks=(\d+) free_blocks=(\d+) used_blocks=(\d+)$',
                      r'^inodes: total=(\d+) free=(\d+) visible_files=(\d+)$',
                      r'^logical quota: used_bytes=(\d+) quota_bytes=25165824 file_limit_bytes=1048576$')
            values = []
            for field in fields:
                match = re.findall(field, section, re.M)
                if len(match) != 1:
                    raise ValueError('df: missing or duplicate resource fields')
                values.extend(map(int, match[0] if isinstance(match[0], tuple) else [match[0]]))
            if values[0] != values[1] + values[2] or values[4] >= values[3]:
                raise ValueError('df: inconsistent physical counters')
            reports.append(values)
    return reports


def compare(reports):
    (before, created), (persisted, removed), (rebooted,) = reports
    if created != persisted or before != removed or removed != rebooted:
        raise ValueError('filesystem counters did not persist or return to the initial baseline')
    if not (created[4] == before[4] - 2 and created[6] == before[6] + 7 and created[1] < before[1]):
        raise ValueError('directory and file did not allocate expected resources')


@contextmanager
def staged_apps(target, directory, apps, initial=None):
    binaries = target / 'apps/riscv64gc-unknown-none-elf/release'
    with tempfile.TemporaryDirectory(prefix='apps-', dir=directory) as tmp:
        bundle = Path(tmp)
        for name in apps:
            shutil.copyfile(binaries / name, bundle / name)
        if initial is not None:
            shutil.copyfile(binaries / initial, bundle / 'io-init')
        yield bundle


def fresh_image(packer, target, image, apps, initial=None):
    with staged_apps(target, image.parent, apps, initial) as bundle:
        subprocess.run([packer, image, bundle], check=True)
        return {p.name: dict(size=p.stat().st_size, sha256=digest(p)) for p in sorted(bundle.iterdir())}


def update_apps(target, image, *, journal=False):
    validate_private_image(image, journal=journal)
    with staged_apps(target, image.parent, APPS) as bundle:
        # Use the same offline transaction and QEMU-compatible lock as the legacy kernel.
        env = dict(os.environ, MINIOS_ARCEOS_TARGET=str(target / 'host'))
        completed = subprocess.run(
            ['bash', 'migration/arceos/env.sh', sys.executable, 'scripts/fs_image.py',
             '--image', image, '--apps', bundle, '--update'],
            cwd=ROOT, env=env, text=True, capture_output=True)
        if completed.returncode:
            print(completed.stderr, end='', file=sys.stderr)
            completed.check_returncode()
        return completed.stdout.strip()


def validate_private_image(image, *, journal=False):
    mode = image.lstat()
    mib = 34 if journal else 32
    if not stat.S_ISREG(mode.st_mode) or mode.st_nlink != 1 or mode.st_size != mib * 1024 * 1024:
        raise ValueError(f'expected a private {mib} MiB regular image')


def build(feature, log_path):
    cache = Path(os.getenv('MINIOS_ARCEOS_CACHE', Path.home() / '.cache/minios-arceos'))
    target = Path(os.getenv('MINIOS_ARCEOS_TARGET', cache / 'target'))
    env = dict(os.environ, MINIOS_ARCEOS_FEATURES=feature, MINIOS_HEAP_ROUNDS='1', MINI_OS_FD_ROUNDS='8')
    with log_path.open('wb') as log:
        subprocess.run(['bash', 'migration/arceos/build.sh'], cwd=ROOT, env=env, check=True, stdout=log, stderr=subprocess.STDOUT)
        subprocess.run(['bash', 'migration/arceos/env.sh', 'cargo', 'build', '--locked', '-p', 'fs-pack',
                        '--release', '--target-dir', target / 'host'], cwd=ROOT, env=env, check=True, stdout=log, stderr=subprocess.STDOUT)
    return target, target / 'host/release/fs-pack'


def disk_directory(out):
    disks = out / 'disks'
    if disks.is_symlink() or out.resolve() != out:
        raise ValueError('refusing redirected disk directory')
    disks.mkdir(exist_ok=True)
    return disks


def qemu(binary, image, *, read_only=False, journal=False):
    validate_private_image(image, journal=journal)
    if digest(FIRMWARE) != FIRMWARE_SHA256:
        raise ValueError('OpenSBI digest mismatch')
    drive = f'if=none,file={image},format=raw,id=minios'
    if journal:
        drive += ',cache=writethrough'
    if read_only:
        drive += ',readonly=on'
    return ['qemu-system-riscv64', '-machine', 'virt', '-m', '128M', '-smp', '1',
            '-bios', str(FIRMWARE), '-device', f'loader,file={binary},addr=0x80200000',
            '-drive', drive,
            '-device', 'virtio-blk-device,drive=minios', '-nographic', '-no-reboot']


class ImageUnavailable(ValueError):
    """The selected mode needs a pre-existing private Shell image."""


def main(check=False, update=False, read_only=False):
    out = ROOT / 'build/arceos'
    out.mkdir(parents=True, exist_ok=True)
    record = dict(status='building', boots=[],
                  started_utc=datetime.datetime.now(datetime.timezone.utc).isoformat())
    result = out / 'disk-shell-result.json'
    result.write_text(json.dumps(record, indent=2))
    try:
        disks = disk_directory(out)
        if read_only or update:
            # Reject a missing disk before compiling. The actual consumer
            # validates the image again after the build.
            option = '--read-only' if read_only else '--update'
            image = disks / 'shell.img'
            try:
                validate_private_image(image)
            except (FileNotFoundError, ValueError) as error:
                message = f'{option} requires an existing private 32 MiB disk at {image}'
                record['error'] = message
                raise ImageUnavailable(message) from error
        target, packer = build('disk-shell', out / 'disk-shell-build.log')
        directory = Path(tempfile.mkdtemp(prefix='check-', dir=disks)) if check else disks
        image = directory / 'shell.img'
        if update:
            validate_private_image(image)
            record.update(image=str(image.relative_to(ROOT)), before_sha256=digest(image))
            record['transaction'] = update_apps(target, image)
            record.update(status='updated', after_sha256=digest(image))
            print(record['transaction'], flush=True)
            return
        if not read_only and not image.exists() and not image.is_symlink():
            record['seeded_apps'] = fresh_image(packer, target, image, APPS)
        binary = out / 'arceos_riscv64-qemu-virt.bin'
        command = qemu(binary, image, read_only=read_only)
        record.update(command=command, image=str(image.relative_to(ROOT)), elf_sha256=digest(binary.with_suffix('.elf')),
                      binary_sha256=digest(binary), firmware_sha256=FIRMWARE_SHA256)
        if check:
            reports = []
            for i, commands in enumerate(BOOTS, 1):
                serial = out / f'disk-shell-{i}.log'
                boot = dict(commands=commands, before_sha256=digest(image))
                record['boots'].append(boot)
                with serial.open('wb') as log:
                    try:
                        text = session(command, log, commands)
                    finally:
                        log.flush()
                        boot['serial_sha256'] = digest(serial)
                        boot['after_sha256'] = digest(image)
                boot['df'] = counters(text, commands, record['seeded_apps'])
                reports.append(boot['df'])
                boot['offline'] = subprocess.check_output([packer, image, '--check'], text=True).strip()
                print(f'boot {i}: {boot["offline"]}', flush=True)
            compare(reports)
            record['device'] = []
            check_device(binary, image, out, qemu, record['device'],
                         target / 'apps/riscv64gc-unknown-none-elf/release', packer)
            record['rejections'] = []
            check_boot_failures(packer, binary, out, directory, qemu, record['rejections'])
            # Only this run's freshly created test image is disposable.
            image.unlink()
            directory.rmdir()
        else:
            interactive(command, sys.stdout.buffer)
        record['status'] = 'passed' if check else 'exited'
    except BaseException:
        record['status'] = 'failed'
        raise
    finally:
        record['ended_utc'] = datetime.datetime.now(datetime.timezone.utc).isoformat()
        result.write_text(json.dumps(record, indent=2))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--check', action='store_true', help='verify persistent boots and rejected boot images')
    mode.add_argument('--update', action='store_true', help='update programs on the existing offline ArceOS disk')
    mode.add_argument('--read-only', action='store_true', help='boot an existing private disk with writes disabled')
    args = parser.parse_args()
    try:
        main(args.check, args.update, args.read_only)
    except ImageUnavailable as error:
        parser.error(str(error))
