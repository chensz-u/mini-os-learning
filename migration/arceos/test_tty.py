import unittest

from tty_acceptance import verify_tty


class ConsoleWait(unittest.TestCase):
    rows = """MINIOS ARCEOS process launch case=io-init pid=5
MINIOS ARCEOS process fork parent=5 child=6 mode=cow
MINIOS ARCEOS process fork parent=5 child=8 mode=cow
USER tty waiting both=6+8 send=A
MINIOS ARCEOS process exit pid=8 status=65
MINIOS ARCEOS process waited parent=5 child=8 status=65
USER tty first=8 value=65 remaining=6 send=B
MINIOS ARCEOS process exit pid=6 status=66
MINIOS ARCEOS process waited parent=5 child=6 status=66
USER tty second=6 value=66 closed=-9 send=pair
USER tty pair=Z! retry=-14 empty=0 send=burst
USER tty burst bytes=1024 checksum=112048 pipe-eof=0
MINIOS ARCEOS process exit pid=5 status=0
MINIOS ARCEOS console rx_irqs=5
MINIOS ARCEOS io-init stopped status=0"""

    def test_two_readers_in_either_scheduling_order(self):
        self.assertEqual(verify_tty(self.rows)['readers'], [8, 6])

    def test_corrupted_input_or_wake_provenance(self):
        for old, new in [('rx_irqs=5', 'rx_irqs=0'), ('rx_irqs=5', 'rx_irqs=1'),
                         ('remaining=6', 'remaining=8'), ('both=6+8', 'both=6+9'),
                         ('parent=5 child=8 status=65', 'parent=5 child=6 status=65'),
                         ('checksum=112048', 'checksum=112000'), ('retry=-14', 'retry=0')]:
            with self.subTest(old=old, new=new), self.assertRaises(ValueError):
                verify_tty(self.rows.replace(old, new))

    def test_no_child_exit_before_its_input(self):
        lines = self.rows.splitlines()
        lines[6], lines[7] = lines[7], lines[6]
        with self.assertRaises(ValueError):
            verify_tty('\n'.join(lines))
