"""Boot the original MiniOS Shell from a dedicated easy-fs disk on ArceOS."""
import argparse
import datetime
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import tempfile

from firmware import FIRMWARE, FIRMWARE_SHA256
from shell import ROOT, digest
from shell_session import session, verify

APPS = ('shell', 'hello', 'sum', 'upper', 'wc', 'cat', 'cowdemo', 'heapdemo', 'vmstat',
        'mkdir', 'rmdir', 'rm', 'ls', 'pwd', 'df', 'writefile', 'free', 'ps')
PROGRAMS = {
    'df': ('open deleted: files=0 descriptions=0 file_fds=0', [0]),
    'mkdir lesson': ('mkdir: created lesson', [0]),
    'pwd': ('/lesson', [0]),
    'sum 19 23 > note': (None, [0]),
    'cat note | upper | wc': ('bytes=7 lines=1', [0, 0, 0]),
    'ls': ('note 7', [0]),
    'cat note': ('sum=42', [0]),
    'rm note': ('rm: removed note', [0]),
    'rmdir lesson': ('rmdir: removed lesson', [0]),
    'ls /lesson': ('ls: /lesson: -2 (ENOENT)', [1]),
}
BOOTS = (
    ['df', 'mkdir lesson', 'cd lesson', 'pwd', 'sum 19 23 > note',
     'cat note | upper | wc', 'ls', 'df', 'shutdown'],
    ['cd lesson', 'pwd', 'cat note', 'ls', 'df', 'rm note', 'cd /', 'rmdir lesson', 'df', 'shutdown'],
    ['ls /lesson', 'df', 'shutdown'],
)


def counters(serial, commands):
    if serial.split('mini-os> ')[0].splitlines().count('MINIOS ARCEOS mounted easy-fs blocks=65536 size=512') != 1:
        raise ValueError('missing disk mount')
    verify(serial, commands, PROGRAMS)
    reports = []
    for cmd, section in zip(commands, serial.split('mini-os> ')[1:]):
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


def fresh_image(packer, target, image, apps, initial=None):
    with tempfile.TemporaryDirectory(prefix='apps-', dir=image.parent) as tmp:
        for name in apps:
            shutil.copyfile(target / 'apps/riscv64gc-unknown-none-elf/release' / name, Path(tmp) / name)
        if initial is not None:
            shutil.copyfile(target / 'apps/riscv64gc-unknown-none-elf/release' / initial, Path(tmp) / 'io-init')
        subprocess.run([packer, image, tmp], check=True)


def validate_private_image(image):
    mode = image.lstat()
    if not stat.S_ISREG(mode.st_mode) or mode.st_nlink != 1 or mode.st_size != 32 * 1024 * 1024:
        raise ValueError('expected a private 32 MiB regular image')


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


def qemu(binary, image):
    validate_private_image(image)
    if digest(FIRMWARE) != FIRMWARE_SHA256:
        raise ValueError('OpenSBI digest mismatch')
    return ['qemu-system-riscv64', '-machine', 'virt', '-m', '128M', '-smp', '1',
            '-bios', str(FIRMWARE), '-device', f'loader,file={binary},addr=0x80200000',
            '-drive', f'if=none,file={image},format=raw,id=minios',
            '-device', 'virtio-blk-device,drive=minios', '-nographic', '-no-reboot']


def main(check=False):
    out = ROOT / 'build/arceos'
    out.mkdir(parents=True, exist_ok=True)
    record = dict(status='building', boots=[], apps=list(APPS),
                  started_utc=datetime.datetime.now(datetime.timezone.utc).isoformat())
    result = out / 'disk-shell-result.json'
    result.write_text(json.dumps(record, indent=2))
    try:
        target, packer = build('disk-shell', out / 'disk-shell-build.log')
        disks = disk_directory(out)
        directory = Path(tempfile.mkdtemp(prefix='check-', dir=disks)) if check else disks
        image = directory / 'shell.img'
        if not image.exists() and not image.is_symlink():
            fresh_image(packer, target, image, APPS)
        binary = out / 'arceos_riscv64-qemu-virt.bin'
        command = qemu(binary, image)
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
                boot['df'] = counters(text, commands)
                reports.append(boot['df'])
                boot['offline'] = subprocess.check_output([packer, image, '--check'], text=True).strip()
                print(f'boot {i}: {boot["offline"]}', flush=True)
            compare(reports)
            # Only this run's freshly created test image is disposable.
            image.unlink()
            directory.rmdir()
        else:
            subprocess.run(command, check=True)
        record['status'] = 'passed' if check else 'exited'
    except BaseException:
        record['status'] = 'failed'
        raise
    finally:
        record['ended_utc'] = datetime.datetime.now(datetime.timezone.utc).isoformat()
        result.write_text(json.dumps(record, indent=2))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true', help='verify three boots on one fresh test image')
    main(parser.parse_args().check)
