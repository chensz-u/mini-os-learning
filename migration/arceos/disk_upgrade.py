"""Upgrade a temporary v0.4.1 disk to the ArceOS user Shell and preserve live user data."""
import datetime
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from disk_shell import APPS, ROOT, build, digest, disk_directory, qemu, update_apps
from journal_shell import copy_volume
from journal_acceptance import require_replay
from shell_session import RELAY_REPORT, SHARE_REPORT, session
from upgrade_acceptance import current, historical

V041 = '7d2449ef0be21d6e64c46cf11bca9b4d653394ce'
FILES = {'cat kept.txt': 'from-v041', 'cat note.txt': 'keep-my-note'}
OLD_READS = {cmd: (f'[cat] {value}', 0) for cmd, value in FILES.items()}
OLD_WRITES = {'writefile kept.txt from-v041': ('[writefile] kept.txt bytes=9', 0),
              'writefile note.txt keep-my-note': ('[writefile] note.txt bytes=12', 0)}


def now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat()


def main():
    out = ROOT / 'build/arceos'
    out.mkdir(parents=True, exist_ok=True)
    evidence = out / 'disk-upgrade-result.json'
    record = dict(status='failed', started_utc=now(), historical_commit=V041, boots=[])
    def boot(label, command, disk, commands):
        log = out / f'disk-upgrade-{label}.log'
        entry = dict(label=label, command=command, inputs=commands, before=digest(disk))
        record['boots'].append(entry)
        with log.open('wb') as raw:
            try:
                return session(command, raw, commands)
            finally:
                raw.flush()
                entry.update(serial_sha256=digest(log), after=digest(disk))
    try:
        target, packer = build('disk-shell', out / 'disk-upgrade-build.log')
        binary = out / 'arceos_riscv64-qemu-virt.bin'
        record.update(binary_sha256=digest(binary), elf_sha256=digest(binary.with_suffix('.elf')))
        directory = Path(tempfile.mkdtemp(prefix='upgrade-', dir=disk_directory(out)))
        image = directory / 'shell.img'
        record['image'] = str(image.relative_to(ROOT))
        with tempfile.TemporaryDirectory(prefix='minios-historical-') as tmp:
            old = Path(tmp) / 'source'
            subprocess.run(['git', 'clone', '--quiet', '--no-hardlinks', '--no-checkout', ROOT, old], check=True)
            subprocess.run(['git', 'checkout', '--quiet', '--detach', V041], check=True, cwd=old)
            env = dict(os.environ, CARGO_TARGET_DIR=str(Path(tmp) / 'old-target'))
            # Follow the current checkout's registry configuration in this private clone.
            if not (ROOT / '.cargo/config.toml').exists():
                (old / '.cargo/config.toml').unlink()
            with (out / 'disk-upgrade-historical-build.log').open('wb') as log:
                for args in (['scripts/build.py', 'shell'], ['scripts/fs_image.py', '--image', image, '--apps', 'build/fs-apps']):
                    subprocess.run([sys.executable, *args], cwd=old, env=env, stdout=log, stderr=subprocess.STDOUT, check=True)
            record['old_kernel_sha256'] = digest(old / 'build/kernel.bin')
            record['old_shell_sha256'] = digest(old / 'build/fs-apps/shell')
            # This releases the historical runner's command as JSON without using its
            # main entry point, which otherwise selects the checkout's manual disk.
            old_command = json.loads(subprocess.check_output([sys.executable, '-c',
                'import json,sys;sys.path.insert(0,"scripts");from run import command;print(json.dumps(command(sys.argv[1])))',
                str(image)], cwd=old, text=True))
            checks = {**OLD_WRITES, **OLD_READS}
            commands = [*checks, 'shutdown']
            historical(boot('old', old_command, image, commands), commands, checks, 'RESULT shell session-complete')
        migrated = qemu(binary, image)
        reads = {**OLD_READS, 'upper': ('[shell] exec failed=-2 (ENOENT)', 127)}
        commands = [*reads, 'shutdown']
        historical(boot('old-apps', migrated, image, commands), commands, reads, 'MINIOS ARCEOS shell stopped status=0')
        if record['boots'][-1]['before'] != record['boots'][-1]['after']:
            raise ValueError('read-only boot changed the historical disk')

        collision = directory / 'collision.img'
        shutil.copyfile(image, collision)
        commands = ['writefile upper preserve', 'cat upper', 'shutdown']
        checks = {commands[0]: ('[writefile] upper bytes=8', 0), commands[1]: ('[cat] preserve', 0)}
        historical(boot('collision', qemu(binary, collision), collision, commands), commands, checks,
                   'MINIOS ARCEOS shell stopped status=0')
        before = digest(collision)
        try:
            update_apps(target, collision)
        except subprocess.CalledProcessError as exc:
            if 'refuses to overwrite data file: upper' not in (exc.stderr or ''):
                raise
            record['collision'] = dict(exit=exc.returncode, before=before, after=digest(collision), error=exc.stderr.strip())
        else:
            raise AssertionError('update overwrote a user file named upper')
        if digest(collision) != before:
            raise ValueError('failed transaction changed the historical disk')
        collision.unlink()

        # Convert a separate copy of the historical disk. Both paths must
        # keep the student's data and accept the new user programs.
        volume = directory / 'journal.img'
        record['conversion'] = copy_volume(packer, image, volume)
        record['journal_transaction'] = update_apps(target, volume, journal=True)
        record['transaction'] = update_apps(target, image)
        record['catalog'] = {name: digest(target / 'apps/riscv64gc-unknown-none-elf/release' / name) for name in APPS}
        if record['catalog']['shell'] == record['old_shell_sha256']:
            raise ValueError('test requires two distinct Shell binaries')
        outputs = {cmd: (data, [0]) for cmd, data in FILES.items()}
        outputs.update({'sum 19 23 | upper | wc': ('bytes=7 lines=1', [0, 0, 0]),
                        'mkdir keep': ('mkdir: created keep', [0]), 'sum 1 2 > keep/value': (None, [0]),
                        'cat keep/value': ('sum=3', [0]),
                        'vmstat share': (SHARE_REPORT, [0]), 'vmstat relay': (RELAY_REPORT, [0])})
        commands = [*FILES, 'sum 19 23 | upper | wc', 'mkdir keep', 'sum 1 2 > keep/value', 'cat keep/value', 'shutdown']
        current(boot('new', migrated, image, commands), commands, outputs, FILES)
        # Repeat on a disk containing a directory and a newly created data file.
        record['tree_transaction'] = update_apps(target, image)
        # A stale vmstat binary cannot exercise either new shared-memory call.
        restart = [*FILES, 'cat keep/value', 'vmstat share', 'vmstat relay', 'shutdown']
        current(boot('restart', migrated, image, restart), restart, outputs, FILES)
        if record['boots'][-1]['before'] != record['boots'][-1]['after']:
            raise ValueError('read-only restart changed the updated tree')
        record['offline'] = subprocess.check_output([packer, image, '--check'], text=True).strip()
        journal = qemu(binary, volume, journal=True)
        commands = [*FILES, 'sum 19 23 | upper | wc', 'mkdir keep', 'sum 1 2 > keep/value', 'cat keep/value', 'shutdown']
        text = boot('journal', journal, volume, commands)
        require_replay(text, 0)
        current(text, commands, outputs, FILES)
        record['journal_tree_transaction'] = update_apps(target, volume, journal=True)
        text = boot('journal-restart', qemu(binary, volume, journal=True, read_only=True), volume, restart)
        require_replay(text, 0)
        current(text, restart, outputs, FILES)
        if record['boots'][-1]['before'] != record['boots'][-1]['after']:
            raise ValueError('read-only restart changed the updated journal volume')
        record['journal_offline'] = subprocess.check_output([packer, volume, '--check'], text=True).strip()
        volume.unlink()
        image.unlink()
        directory.rmdir()
        record['status'] = 'passed'
        print(f"v0.4.1 to ArceOS: {len(record['boots'])} boots, {len(APPS)} apps, {record['offline']}")
    finally:
        record['ended_utc'] = now()
        evidence.write_text(json.dumps(record, indent=2))


if __name__ == '__main__':
    main()
