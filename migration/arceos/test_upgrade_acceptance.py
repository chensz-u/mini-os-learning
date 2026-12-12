import unittest

from upgrade_acceptance import current, historical


class UpgradedOutput(unittest.TestCase):
    raw = """MINIOS ARCEOS process launch case=shell pid=4
[shell] user mode ready
mini-os> cat note.txt
MINIOS ARCEOS process fork parent=4 child=7 mode=cow
MINIOS ARCEOS exec committed pid=7 api=1008 old_root=0x40 new_root=0x60 argc=2 entry=0x10000 sp=0x70000
saved bytesMINIOS ARCEOS process exit pid=7 status=0
MINIOS ARCEOS process waited parent=4 child=7 status=0
[shell] stage=0 child=7 exit=0
mini-os> shutdown
MINIOS ARCEOS process exit pid=4 status=0
MINIOS ARCEOS shell stopped status=0
"""
    def test_raw_bytes_must_end_at_the_actual_child_exit(self):
        def check(text):
            current(text, ['cat note.txt', 'shutdown'], {'cat note.txt': ('saved bytes', [0])},
                    {'cat note.txt': 'saved bytes'})
        check(self.raw)
        for old, new in [('saved bytes', 'saved byte'), ('saved bytes', 'saved bytes\nX'),
                         ('exit pid=7', 'exit pid=8'), ('stage=0 child=7', 'stage=0 child=6'),
                         ('exit pid=4', 'exit pid=6')]:
            with self.subTest(old=old), self.assertRaises((ValueError, AssertionError)):
                check(self.raw.replace(old, new))

    def test_historical_data_is_bound_to_its_own_command(self):
        text = ('[shell] user mode ready\nmini-os> cat one\n[cat] a\n[shell] child exit=0\n'
                'mini-os> cat two\n[cat] b\n[shell] child exit=0\nmini-os> shutdown\nRESULT shell session-complete\n')
        def check(s):
            historical(s, ['cat one', 'cat two', 'shutdown'], {'cat one': ('[cat] a', 0),
                       'cat two': ('[cat] b', 0)}, 'RESULT shell session-complete')
        check(text)
        with self.assertRaises(ValueError):
            check(text.replace('[cat] a', '[cat] b').replace('two\n[cat] b', 'two\n[cat] a'))
