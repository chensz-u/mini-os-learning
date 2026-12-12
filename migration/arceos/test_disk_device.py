"""A guest error must not look like ordinary Shell shutdown, or vice versa."""
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from disk_device import check_rejected_boot, check_reopened_data, unique_sector, verify_device_errors
from disk_shell import main, qemu
from shell_session import verify


class DiskDevice(unittest.TestCase):
    def test_offline_modes_reject_missing_disk_before_build(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            with patch('disk_shell.ROOT', root), patch('disk_shell.build', side_effect=AssertionError('unexpected build')) as build:
                for options in (dict(read_only=True), dict(update=True)):
                    with self.subTest(options=options), self.assertRaisesRegex(ValueError, 'existing.*shell.img'):
                        main(**options)
                    result = json.loads((root / 'build/arceos/disk-shell-result.json').read_text())
                    self.assertEqual(result['status'], 'failed')
                    self.assertFalse((root / 'build/arceos/disks/shell.img').exists())
                build.assert_not_called()

    def test_read_only_is_a_device_option_not_a_discard_overlay(self):
        with tempfile.TemporaryDirectory() as directory:
            image = Path(directory) / 'private.img'
            with patch('disk_shell.digest', return_value='ok'), patch('disk_shell.FIRMWARE_SHA256', 'ok'):
                with self.assertRaises(FileNotFoundError):
                    qemu('kernel.bin', image, read_only=True)
                with image.open('xb') as backing:
                    backing.truncate(32 * 1024 * 1024)
                for mode in [False, True]:
                    args = qemu('kernel.bin', image, read_only=mode)
                    options = args[args.index('-drive') + 1].split(',')
                    self.assertEqual('readonly=on' in options, mode)
                    self.assertNotIn('-snapshot', args)
                    self.assertIn(f'file={image}', options)

    def test_shutdown_belongs_to_the_actual_shell_and_sync(self):
        header = ('MINIOS ARCEOS process launch case=shell pid=7\n'
                  '[shell] user mode ready\nmini-os> shutdown\n')
        exited = 'MINIOS ARCEOS process exit pid=7 status=0\n'
        reason = 'MINIOS ARCEOS disk error op=flush errno=-5'
        error = reason + '\nMINIOS ARCEOS boot failed stage=sync errno=-5\n'
        ok = 'MINIOS ARCEOS shell stopped status=0\n'
        verify(header + exited + ok, ['shutdown'])
        verify(header + exited + error, ['shutdown'], sync_error=reason)
        for end in (exited + error, exited + ok):
            for bad in [end.replace('pid=7', 'pid=8'), end.replace('status=0', 'status=1'),
                        end.splitlines(True)[1] + exited, end + ok, end + error,
                        end + 'KERNEL PANIC\n']:
                with self.subTest(end=bad), self.assertRaises(AssertionError):
                    verify(header + bad, ['shutdown'], sync_error=reason if error in end else None)
        for rejected in [ok, error.split('\n', 1)[1], error.replace('flush', 'read'), reason + '\n' + error]:
            with self.assertRaises(AssertionError):
                verify(header + exited + rejected, ['shutdown'], sync_error=reason)
        with self.assertRaises(AssertionError):
            verify(header + exited + error, ['shutdown'])
        with self.assertRaises(AssertionError):
            verify(header + exited + error.replace('-5', '-50'), ['shutdown'], sync_error=reason)

    def test_io_rejection_requires_the_same_child_and_never_a_commit(self):
        programs = {'sum 1 2': ('[shell] exec failed=-5 (EIO)', [127])}
        expected = dict(exec_errors={'sum 1 2': -5})
        text = ('MINIOS ARCEOS process launch case=shell pid=7\n'
                '[shell] user mode ready\nmini-os> sum 1 2\n'
                'MINIOS ARCEOS process fork parent=7 child=9 mode=cow\n'
                'MINIOS ARCEOS exec rejected pid=9 error=-5\n'
                '[shell] exec failed=-5 (EIO)\n'
                'MINIOS ARCEOS process exit pid=9 status=127\n'
                'MINIOS ARCEOS process waited parent=7 child=9 status=127\n'
                '[shell] stage=0 child=9 exit=127\n'
                'mini-os> shutdown\nMINIOS ARCEOS process exit pid=7 status=0\n'
                'MINIOS ARCEOS shell stopped status=0\n')
        commands = ['sum 1 2', 'shutdown']
        verify(text, commands, programs, **expected)
        for old, new in [('error=-5', 'error=-50'), ('rejected pid=9', 'rejected pid=8'),
                         ('status=127', 'status=0'), ('[shell] exec failed=-5 (EIO)', ''),
                         ('[shell] exec', 'MINIOS ARCEOS exec committed pid=9 api=1008\n[shell] exec')]:
            with self.subTest(old=old), self.assertRaises(AssertionError):
                verify(text.replace(old, new), commands, programs, **expected)

    def test_fault_sector_must_be_unique_aligned_and_complete(self):
        body = b'A' * 511 + b'B'
        self.assertEqual(unique_sector(bytes(512) + body, bytes(512) + body), 1)
        for image in (body + body, b'.' + body, body[:-1], bytes(512)):
            with self.subTest(length=len(image)), self.assertRaises(ValueError):
                unique_sector(image, body)

    def test_early_read_failure_cannot_reach_userspace_or_claim_success(self):
        end = 'MINIOS ARCEOS boot failed stage=read errno=-5\n'
        check_rejected_boot(end, 'read')
        for invalid in [end + end, end.replace('-5', '-50'), end.replace('read', 'mount'),
                        'MINIOS ARCEOS process launch case=shell pid=3\n' + end,
                        end + 'MINIOS ARCEOS shell stopped status=0\n', 'panicked at io\n' + end]:
            with self.subTest(invalid=invalid), self.assertRaises(AssertionError):
                check_rejected_boot(invalid, 'read')

    def test_after_reboot_an_append_must_be_present_exactly_once(self):
        head = 'mini-os> cat output\n'
        tail = 'MINIOS ARCEOS process exit pid=5 status=0\nmini-os> shutdown\n'
        check_reopened_data(head + 'sum=41\nsum=585987\n' + tail)
        for bad in ['sum=41\n', 'sum=585987\n', 'sum=41\nsum=585987\nsum=585987\n',
                    'sum=585987\nsum=41\n', 'sum=41\nmini-os> sum 3 4\nsum=585987\n']:
            with self.subTest(data=bad), self.assertRaises(AssertionError):
                check_reopened_data(head + bad + tail)

    def test_same_errno_from_an_unrelated_sector_or_operation_is_not_evidence(self):
        line = 'MINIOS ARCEOS disk error op=read sector=123 errno=-5\n'
        verify_device_errors(line, 'read-error', 123)
        for wrong in ['', line * 2, line.replace('123', '1234'), line.replace('read', 'write'),
                      line.replace('-5', '-50')]:
            with self.subTest(wrong=wrong), self.assertRaises(AssertionError):
                verify_device_errors(wrong, 'read-error', 123)
        write = line.replace('read', 'write')
        verify_device_errors(write * 2, 'write-error', 123)
        with self.assertRaises(AssertionError):
            verify_device_errors(write, 'write-error', 123)
        with self.assertRaises(AssertionError):
            verify_device_errors(write, 'abort', None)
