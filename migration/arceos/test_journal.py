"""Regression cases for disk selection and the serial recovery contract."""
from argparse import Namespace
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

from disk_shell import validate_private_image
from journal_acceptance import require_failed_write, require_rejection, require_replay
from journal_shell import copy_volume, launch


class JournalTests(unittest.TestCase):
    def test_update_and_readonly_never_seed_a_missing_journal(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            with patch('journal_shell.ROOT', root), patch('journal_shell.build') as build:
                for readonly in (False, True):
                    args = Namespace(read_only=readonly, update=not readonly, import_raw=None, check=False)
                    with self.subTest(readonly=readonly), self.assertRaises(FileNotFoundError):
                        launch(args)
                    self.assertFalse((root / 'build/arceos/disks/journal.img').exists())
                build.assert_not_called()

    def test_modes_never_accept_each_others_image_or_alias(self):
        with tempfile.TemporaryDirectory() as tmp:
            disk = Path(tmp) / 'a'
            for journal in (True, False):
                with disk.open('wb') as f:
                    f.truncate((34 if journal else 32) * 1024 * 1024)
                validate_private_image(disk, journal=journal)
                with self.assertRaises(ValueError):
                    validate_private_image(disk, journal=not journal)
                alias = Path(tmp) / 'b'
                os.link(disk, alias)
                with self.assertRaises(ValueError):
                    validate_private_image(disk, journal=journal)
                alias.unlink()

    def test_copy_keeps_source_locked_through_publication(self):
        with tempfile.TemporaryDirectory() as tmp:
            source, dest = (Path(tmp) / name for name in ('raw', 'new'))
            with source.open('wb') as disk:
                disk.truncate(32 * 1024 * 1024)
            # A different process plays the updater. Reopening and closing the
            # source to hash it would silently release the parent's POSIX lock.
            probe = [sys.executable, '-c', """import sys, fcntl
with open(sys.argv[1], 'r+b') as f:
    try:
        fcntl.lockf(f, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        sys.exit(17)
""", source]
            check = subprocess.call

            def publish(src, target):
                self.assertEqual(check(probe), 17)
                raise FileExistsError('another launch created the destination')

            with patch('journal_shell.subprocess.run'), patch('journal_shell.subprocess.check_output', return_value='ok'), \
                    patch('journal_shell.os.link', side_effect=publish):
                with self.assertRaises(FileExistsError):
                    copy_volume('packer', source, dest)
            self.assertEqual(check(probe), 0)
            self.assertFalse(dest.exists())

    def test_replay_must_be_exact_and_precede_mount(self):
        replay = 'MINIOS ARCEOS journal v=1 replayed=6\n'
        mounted = 'MINIOS ARCEOS mounted easy-fs blocks=65536 size=512\n'
        require_replay(replay + mounted, 6)
        for wrong in (mounted, replay, replay + replay + mounted, mounted + replay,
                      replay.replace('6', '60') + mounted, replay + mounted + 'MINIOS ARCEOS disk error'):
            with self.subTest(wrong=wrong), self.assertRaises(AssertionError):
                require_replay(wrong, 6)

    def test_live_write_failure_must_belong_to_mkdir(self):
        write = 'MINIOS ARCEOS disk error op=write sector=1 errno=-5\n'
        serial = (
            'MINIOS ARCEOS journal v=1 replayed=0\n'
            'MINIOS ARCEOS mounted easy-fs blocks=65536 size=512\n'
            'MINIOS ARCEOS process launch case=shell pid=4\n[shell] user mode ready\n'
            'mini-os> mkdir lesson\nMINIOS ARCEOS process fork parent=4 child=5 mode=cow\n'
            'MINIOS ARCEOS exec committed pid=5 api=1008 old_root=0x1 new_root=0x2 argc=2 entry=0x3 sp=0x4\n'
            + write +
            'mkdir: lesson: -5 (EIO)\nMINIOS ARCEOS process exit pid=5 status=1\n'
            'MINIOS ARCEOS process waited parent=4 child=5 status=1\n[shell] stage=0 child=5 exit=1\n'
            'mini-os> sum 1 2\nMINIOS ARCEOS process fork parent=4 child=6 mode=cow\n'
            'MINIOS ARCEOS exec rejected pid=6 error=-5\n[shell] exec failed=-5 (EIO)\n'
            'MINIOS ARCEOS process exit pid=6 status=127\n'
            'MINIOS ARCEOS process waited parent=4 child=6 status=127\n[shell] stage=0 child=6 exit=127\n'
            'mini-os> shutdown\nMINIOS ARCEOS process exit pid=4 status=0\n'
            'MINIOS ARCEOS disk state=aborted\nMINIOS ARCEOS boot failed stage=sync errno=-5\n'
        )
        require_failed_write(serial, 1)
        for wrong in (serial.replace(write, ''), serial.replace('sector=1 ', 'sector=10 '),
                      serial.replace(write, write * 2), serial.replace('state=aborted', 'state=ok'),
                      serial.replace(write, '').replace('mini-os> sum 1 2\n', 'mini-os> sum 1 2\n' + write)):
            with self.assertRaises(AssertionError):
                require_failed_write(wrong, 1)

    def test_rejected_volume_does_not_publish_a_root_or_start_userspace(self):
        failure = 'MINIOS ARCEOS boot failed stage=mount errno=-5\n'
        require_rejection(failure, -5)
        for wrong in (failure * 2, failure.replace('-5', '-50'), 'mounted easy-fs\n' + failure,
                      'process launch\n' + failure, failure + 'shell stopped'):
            with self.subTest(wrong=wrong), self.assertRaises(AssertionError):
                require_rejection(wrong, -5)
