"""The interactive launcher must distinguish guest startup failure from QEMU exit 0."""
import io
import sys
import unittest

from shell_session import interactive


class InteractiveBoot(unittest.TestCase):
    def run_guest(self, output):
        terminal = io.BytesIO()
        command = [sys.executable, '-c', 'import sys; sys.stdout.buffer.write(' + repr(output) + ')']
        try:
            interactive(command, terminal)
        finally:
            self.assertEqual(terminal.getvalue(), output)

    def test_clean_exit(self):
        self.run_guest(b'mini-os> shutdown\r\nMINIOS ARCEOS shell stopped status=0\r\n')

    def test_emulator_exit_zero_cannot_hide_guest_failure(self):
        for output in (b'MINIOS ARCEOS boot failed stage=read errno=-2\n',
                       b'mini-os> ', b'MINIOS ARCEOS shell stopped status=01\n',
                       b'MINIOS ARCEOS shell stopped status=0\npanicked at init\n'):
            with self.subTest(output=output), self.assertRaises(RuntimeError):
                self.run_guest(output)
