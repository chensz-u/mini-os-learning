"""Run the MiniOS disk Shell with the ArceOS redo journal enabled."""
import argparse
from datetime import datetime, timezone
import fcntl
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from disk_shell import APPS, build, disk_directory, fresh_image, qemu, update_apps, validate_private_image
from firmware import FIRMWARE_SHA256
from shell import ROOT, digest
from shell_session import interactive


def locked_digest(file):
    # Closing another descriptor to the same inode would release a POSIX lock.
    file.seek(0)
    h = hashlib.sha256()
    for chunk in iter(lambda: file.read(1024 * 1024), b''):
        h.update(chunk)
    return h.hexdigest()


def copy_volume(packer, source, destination):
    """Keep the raw disk offline and publish only a complete, checked copy."""
    validate_private_image(source)
    with source.open('rb') as original, tempfile.TemporaryDirectory(dir=destination.parent) as tmp:
        fcntl.lockf(original, fcntl.LOCK_SH | fcntl.LOCK_NB)
        if not os.path.samestat(os.fstat(original.fileno()), source.lstat()):
            raise ValueError('source changed before the lock was acquired')
        before = locked_digest(original)
        candidate = Path(tmp) / 'volume.img'
        subprocess.run([packer, source, '--journal-copy', candidate], check=True)
        check = subprocess.check_output([packer, candidate, '--check'], text=True).strip()
        if not os.path.samestat(os.fstat(original.fileno()), source.lstat()) or locked_digest(original) != before:
            raise ValueError('source changed during conversion')
        # link fails if the destination exists, including a dangling symlink.
        os.link(candidate, destination)
    return dict(source_sha256=before, volume_sha256=digest(destination), offline=check)


def launch(args):
    out = ROOT / 'build/arceos'
    out.mkdir(exist_ok=True, parents=True)
    disks = disk_directory(out)
    image = disks / 'journal.img'
    if not args.check:
        if args.import_raw and (image.exists() or image.is_symlink()):
            raise ValueError('journal.img already exists, refusing to replace it')
        if args.update or args.read_only or image.exists() or image.is_symlink():
            validate_private_image(image, journal=True)
        if args.import_raw:
            validate_private_image(args.import_raw)

    result = out / 'journal-result.json'
    report = dict(status='failed', started_utc=datetime.now(timezone.utc).isoformat(), runs=[])
    try:
        target, packer = build('disk-shell', out / 'journal-build.log')
        if args.update:
            validate_private_image(image, journal=True)
            report.update(image=str(image.relative_to(ROOT)), before_sha256=digest(image))
            report['transaction'] = update_apps(target, image, journal=True)
            report.update(status='updated', after_sha256=digest(image))
            print(report['transaction'])
            return
        binary = out / 'arceos_riscv64-qemu-virt.bin'
        report.update(elf_sha256=digest(binary.with_suffix('.elf')), binary_sha256=digest(binary),
                      firmware_sha256=FIRMWARE_SHA256)
        with tempfile.TemporaryDirectory(prefix='journal-') as tmp:
            if args.check:
                image = Path(tmp) / 'test.img'
            if args.import_raw:
                report['conversion'] = copy_volume(packer, args.import_raw, image)
                report['status'] = 'imported'
                print(f'Created {image}. The original disk was not modified.')
                return
            if not image.exists():
                if args.read_only:
                    raise ValueError('read-only mode requires an existing journal.img')
                source = Path(tmp) / 'raw.img'
                report['apps'] = fresh_image(packer, target, source, APPS)
                report['conversion'] = copy_volume(packer, source, image)
            if args.check:
                from journal_acceptance import check_recovery
                check_recovery(binary, image, packer, out, report)
                report['status'] = 'passed'
            else:
                command = qemu(binary, image, journal=True, read_only=args.read_only)
                report.update(command=command, before_sha256=digest(image))
                interactive(command, sys.stdout.buffer)
                report['after_sha256'] = digest(image)
                if args.read_only and report['after_sha256'] != report['before_sha256']:
                    raise AssertionError('read-only session changed journal.img')
                report['status'] = 'exited'
    finally:
        report['ended_utc'] = datetime.now(timezone.utc).isoformat()
        result.write_text(json.dumps(report, indent=2))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--check', action='store_true', help='interrupt private test VMs and verify recovery')
    mode.add_argument('--read-only', action='store_true', help='open an existing clean volume without recovery')
    mode.add_argument('--update', action='store_true', help='replace applications on a clean, stopped journal volume')
    mode.add_argument('--import-raw', type=Path, help='copy a stopped private 32 MiB disk into a new journal.img')
    try:
        launch(parser.parse_args())
    except (ValueError, OSError) as error:
        parser.error(str(error))
