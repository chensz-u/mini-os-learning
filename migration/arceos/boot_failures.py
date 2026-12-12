"""Exercise the production disk kernel with private, intentionally unusable boot images."""
from pathlib import Path
import subprocess
import tempfile

from shell import digest


def check_boot_failures(packer, binary, out, directory, qemu, results):
    failures = []
    for stage, errno in [('mount', -22), ('read', -2), ('load', -22)]:
        with tempfile.TemporaryDirectory(prefix='boot-', dir=directory) as tmp:
            image = Path(tmp) / 'shell.img'
            if stage == 'mount':
                with image.open('xb') as backing:
                    backing.truncate(32 * 1024 * 1024)
            else:
                apps = Path(tmp) / 'apps'
                apps.mkdir()
                if stage == 'load':
                    (apps / 'shell').write_bytes(b'\x7fELFtruncated')
                subprocess.run([packer, image, apps], check=True)
            serial = out / f'disk-shell-reject-{stage}.log'
            command = qemu(binary, image)
            before = digest(image)
            with serial.open('wb') as log:
                status = subprocess.run(command, stdin=subprocess.DEVNULL, stdout=log,
                                        stderr=subprocess.STDOUT, timeout=30).returncode
            text = serial.read_text(errors='replace')
            after = digest(image)
            expected = f'MINIOS ARCEOS boot failed stage={stage} errno={errno}'
            errors = [line for line in text.splitlines() if line.startswith('MINIOS ARCEOS boot failed')]
            forbidden = ('panicked at', 'KERNEL PANIC', 'process launch', 'mini-os> ', 'shell stopped')
            passed = (status == 0 and before == after and errors == [expected]
                      and not any(marker in text for marker in forbidden))
            results.append(dict(stage=stage, expected_errno=errno, command=command, qemu_exit=status,
                                before_sha256=before, after_sha256=after, serial_sha256=digest(serial),
                                passed=passed))
            if not passed:
                failures.append(stage)
    if failures:
        raise AssertionError(f'boot errors not handled cleanly: {failures}; see disk-shell-reject-*.log')
