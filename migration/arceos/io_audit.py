"""Verify file descriptions, pipe lifetimes and interrupt-driven serial input on a dedicated disk."""
import argparse
import datetime
import json
from pathlib import Path
import subprocess
import tempfile

from disk_shell import ROOT, build, digest, disk_directory, fresh_image, qemu
from io_acceptance import verify
from shell_session import exchange
from tty_acceptance import BURST, verify_tty

CASES = {'fd': ('fd_lifecycle', ('fd_exec_check',)),
         'pipe': ('pipe_lifecycle', ('pipe_exec_check', 'fault')),
         'tty': ('console_wait', ())}


def main(cases):
    out = ROOT / 'build/arceos'
    out.mkdir(parents=True, exist_ok=True)
    target, packer = build('disk-io-audit', out / 'io-audit-build.log')
    binary = out / 'arceos_riscv64-qemu-virt.bin'
    for name in cases:
        initial, apps = CASES[name]
        directory = Path(tempfile.mkdtemp(prefix=f'{name}-', dir=disk_directory(out)))
        image = directory / 'audit.img'
        serial = out / f'io-audit-{name}.log'
        result = out / f'io-audit-{name}-result.json'
        record = dict(elf_sha256=digest(binary.with_suffix('.elf')), binary_sha256=digest(binary),
                      initial=initial, initial_sha256=digest(target / 'apps/riscv64gc-unknown-none-elf/release' / initial),
                      started_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(), status='failed')
        try:
            fresh_image(packer, target, image, apps, initial)
            command = qemu(binary, image)
            record.update(command=command, before_sha256=digest(image))
            with serial.open('wb') as log:
                if name == 'tty':
                    exchange(command, log, [(b' send=A', b'A'), (b' send=B', b'B'),
                                            (b' send=pair', b'Z!'), (b' send=burst', BURST)], timeout=60)
                    status = 0
                else:
                    status = subprocess.run(command, stdout=log, stderr=subprocess.STDOUT,
                                            stdin=subprocess.DEVNULL, timeout=900).returncode
            record['qemu_exit'] = status
            text = serial.read_text(errors='replace')
            if status:
                raise AssertionError(f'{name}: QEMU exited {status}; see {serial}')
            record['verified'] = verify_tty(text) if name == 'tty' else verify(name, text)
            record['fs_check'] = subprocess.check_output([packer, image, '--check'], text=True).strip()
            record['after_sha256'] = digest(image)
            image.unlink()
            directory.rmdir()
            record['status'] = 'passed'
            print(f'{name} audit: {record["fs_check"]}', flush=True)
        finally:
            if serial.exists():
                record['serial_sha256'] = digest(serial)
            record['ended_utc'] = datetime.datetime.now(datetime.timezone.utc).isoformat()
            result.write_text(json.dumps(record, indent=2))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--case', choices=CASES)
    args = parser.parse_args()
    main([args.case] if args.case else CASES)
