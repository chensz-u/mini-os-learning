import os
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from disk_shell import compare, validate_private_image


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
