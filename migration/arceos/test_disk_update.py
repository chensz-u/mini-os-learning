import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from disk_shell import update_apps


class DiskUpdate(unittest.TestCase):
    def test_update_requires_an_existing_private_image(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            image = root / 'shell.img'
            with patch('disk_shell.subprocess.run') as run:
                with self.assertRaises(FileNotFoundError):
                    update_apps(root, image)
                self.assertFalse(image.exists())
                with image.open('wb') as disk:
                    disk.truncate(32 * 1024 * 1024)
                alias = root / 'other.img'
                os.link(image, alias)
                with self.assertRaises(ValueError):
                    update_apps(root, image)
                image.unlink()
                image.symlink_to(alias)
                with self.assertRaises(ValueError):
                    update_apps(root, image)
                run.assert_not_called()
