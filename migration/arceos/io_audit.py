"""Verify file descriptions, pipe lifetimes and interrupt-driven serial input on a dedicated disk."""
import argparse
import datetime
import json
import os
from pathlib import Path
import subprocess
import tempfile

from disk_shell import ROOT, build, digest, disk_directory, fresh_image, qemu
from disk_device import inject, unique_sector
from io_acceptance import verify
from shell_session import exchange
from tty_acceptance import BURST, verify_tty

CASES = {'fd': ('fd_lifecycle', ('fd_exec_check',)),
         'pipe': ('pipe_lifecycle', ('pipe_exec_check', 'fault')),
         'mmap': ('map_lifecycle', ('exec_child',)),
         'ipc': ('map_ipc', ()),
         'timers': ('wait_tree', ()),
         'tty': ('console_wait', ())}


def main(cases, eager=False, deadline_rounds=8):
    out = ROOT / 'build/arceos'
    out.mkdir(parents=True, exist_ok=True)
    features = 'disk-io-audit,eager-fork' if eager else 'disk-io-audit'
    # Cargo tracks option_env! in the dedicated probe. Ordinary Shell apps
    # do not depend on this variable.
    os.environ['MINIOS_DEADLINE_ROUNDS'] = str(deadline_rounds)
    target, packer = build(features, out / 'io-audit-build.log')
    binary = out / 'arceos_riscv64-qemu-virt.bin'
    for name in cases:
        initial, apps = CASES[name]
        directory = Path(tempfile.mkdtemp(prefix=f'{name}-', dir=disk_directory(out)))
        image = directory / 'audit.img'
        serial = out / f'io-audit-{name}.log'
        result = out / f'io-audit-{name}-result.json'
        record = dict(elf_sha256=digest(binary.with_suffix('.elf')), binary_sha256=digest(binary),
                      features=features, initial=initial, initial_sha256=digest(target / 'apps/riscv64gc-unknown-none-elf/release' / initial),
                      started_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(), status='failed')
        try:
            record['apps'] = fresh_image(packer, target, image, apps, initial)
            command = qemu(binary, image)
            record.update(command=command, before_sha256=digest(image))
            if name == 'mmap':
                app = target / 'apps/riscv64gc-unknown-none-elf/release/exec_child'
                sector = unique_sector(image.read_bytes(), app.read_bytes()[:4096])
                config = directory / 'map.conf'
                record['sector'] = sector
                record['rule'] = inject(command, config, 'read_aio', sector, once=True)
            timeout = max(900, deadline_rounds // 5) if name == 'ipc' else 900
            if name == 'ipc':
                record.update(deadline_rounds=deadline_rounds, timeout_seconds=timeout)
            with serial.open('wb') as log:
                if name == 'tty':
                    exchange(command, log, [(b' send=A', b'A'), (b' send=B', b'B'),
                                            (b' send=pair', b'Z!'), (b' send=burst', BURST)], timeout=60)
                    status = 0
                else:
                    status = subprocess.run(command, stdout=log, stderr=subprocess.STDOUT,
                                            stdin=subprocess.DEVNULL, timeout=timeout).returncode
            record['qemu_exit'] = status
            text = serial.read_text(errors='replace')
            if status:
                raise AssertionError(f'{name}: QEMU exited {status}; see {serial}')
            if name == 'mmap':
                from mmap_acceptance import verify_mmap
                record['verified'] = verify_mmap(text, sector, 'eager' if eager else 'cow')
            elif name == 'timers':
                from timer_acceptance import verify_timers
                record['verified'] = verify_timers(text, 'eager' if eager else 'cow')
            elif name == 'ipc':
                from ipc_acceptance import verify_ipc
                record['verified'] = verify_ipc(text, 'eager' if eager else 'cow', deadline_rounds)
            else:
                record['verified'] = verify_tty(text) if name == 'tty' else verify(name, text)
            record['fs_check'] = subprocess.check_output([packer, image, '--check'], text=True).strip()
            record['after_sha256'] = digest(image)
            if name == 'mmap':
                config.unlink()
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
    parser.add_argument('--eager-fork', action='store_true', help='exercise memory tests with private copies at fork')
    parser.add_argument('--deadline-rounds', type=int, help='1..65536 timed IPC cycles after warmup (default 8)')
    args = parser.parse_args()
    if args.deadline_rounds is not None and (args.case != 'ipc' or not 1 <= args.deadline_rounds <= 65536):
        parser.error('--deadline-rounds requires --case ipc and 1..65536 rounds')
    if args.eager_fork and args.case not in ('mmap', 'ipc', 'timers'):
        parser.error('--eager-fork requires --case mmap, --case ipc or --case timers')
    main([args.case] if args.case else CASES, args.eager_fork, args.deadline_rounds or 8)
