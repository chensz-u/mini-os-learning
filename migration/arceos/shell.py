"""Build and run the user Shell on the RISC-V ArceOS migration kernel."""
import argparse
import datetime
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

from firmware import FIRMWARE, FIRMWARE_SHA256
from shell_session import PROGRAMS, interactive, session, verify

ROOT = Path(__file__).resolve().parents[2]


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main(check=False):
    out = ROOT / 'build/arceos'
    out.mkdir(parents=True, exist_ok=True)
    build = ['bash', 'migration/arceos/build.sh']
    env = dict(os.environ, MINIOS_ARCEOS_FEATURES='user-shell', MINIOS_HEAP_ROUNDS='1')
    record = dict(status='building', build=build, fork_mode='cow', disk_attached=False,
                  started_utc=datetime.datetime.now(datetime.timezone.utc).isoformat())
    result = out / 'shell-result.json'
    result.write_text(json.dumps(record, indent=2))
    try:
        with (out / 'shell-build.log').open('wb') as log:
            subprocess.run(build, cwd=ROOT, env=env, stdout=log, stderr=subprocess.STDOUT, check=True)
        binary = out / 'arceos_riscv64-qemu-virt.bin'
        elf = binary.with_suffix('.elf')
        if digest(FIRMWARE) != FIRMWARE_SHA256:
            raise RuntimeError('OpenSBI digest mismatch')
        command = ['qemu-system-riscv64', '-machine', 'virt', '-m', '128M', '-smp', '1',
                   '-bios', str(FIRMWARE), '-device', f'loader,file={binary},addr=0x80200000',
                   '-nographic', '-no-reboot']
        record.update(status='running', command=command, elf_sha256=digest(elf),
                      binary_sha256=digest(binary), firmware_sha256=FIRMWARE_SHA256)
        if check:
            commands = ['help', *PROGRAMS, 'shutdown']
            record['commands'] = commands
            serial_path = out / 'shell-serial.log'
            with serial_path.open('wb') as log:
                try:
                    serial = session(command, log, commands)
                finally:
                    log.flush()
                    record['serial_sha256'] = digest(serial_path)
            verify(serial, commands)
            print(f'ArceOS user Shell: {len(commands)} commands verified')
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
    parser = argparse.ArgumentParser()
    parser.add_argument('--check', action='store_true', help='drive and verify a serial session')
    main(parser.parse_args().check)
