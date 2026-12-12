import os
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from disk_shell import compare, ordinary_command, validate_private_image


class DiskShell(unittest.TestCase):
    def test_resource_recovery_requires_both_reboots(self):
        clean = [64494, 62412, 2082, 4096, 4076, 19, 10000]
        full = [64494, 62410, 2084, 4096, 4074, 19, 10007]
        compare(((clean, full), (full, clean), (clean,)))
        for rows in (((clean, full), (clean, clean), (clean,)),
                     ((clean, full), (full, full), (clean,)),
                     ((clean, full), (full, clean), (full,)),
                     ((clean, clean), (clean, clean), (clean,))):
            with self.subTest(rows=rows), self.assertRaises(ValueError):
                compare(rows)

    def test_ps_names_and_running_task_match_the_actual_child(self):
        body = 'PID PPID STATE NAME\n4 0 waiting shell\n9 4 running ps\n[shell] stage=0 child=9 exit=0\n'
        ordinary_command('ps', body, '4', {})
        for old, new in [('waiting shell', 'waiting arceos'), ('9 4 running', '9 7 running'),
                         ('4 0 waiting', '4 0 running'), ('child=9', 'child=4')]:
            with self.subTest(old=old), self.assertRaises(ValueError):
                ordinary_command('ps', body.replace(old, new), '4', {})

    def test_disk_inventory_compares_names_and_sizes(self):
        seeded = {'shell': {'size': 400}}
        ordinary_command('ls /', 'shell 400\nnote.txt 0\n', '4', seeded)
        for invalid in ('shell 401\nnote.txt 0\n', 'shell 400\nshell 400\nnote.txt 0\n',
                        'shell 400\nnote.txt 0\nio-init 300\n'):
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                ordinary_command('ls /', invalid, '4', seeded)

    def test_link_to_another_disk_cannot_be_used_for_writes(self):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            image = root / 'shell.img'
            with image.open('wb') as disk:
                disk.truncate(32 * 1024 * 1024)
            validate_private_image(image)
            os.link(image, root / 'manual.img')
            with self.assertRaises(ValueError):
                validate_private_image(image)
            image.unlink()
            image.symlink_to(root / 'manual.img')
            with self.assertRaises(ValueError):
                validate_private_image(image)
