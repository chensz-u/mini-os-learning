import unittest
from shell_session import verify


COMMANDS = ['sum 19 23', 'shutdown']
TRANSCRIPT = '''MINIOS ARCEOS process launch case=shell pid=9
[shell] user mode ready; type help
mini-os> sum 19 23
MINIOS ARCEOS process fork parent=9 child=12 mode=cow
MINIOS ARCEOS exec committed pid=12 api=1008 old_root=0x101000 new_root=0x108000 argc=3 entry=0x10000 sp=0x7fffd0
sum=42
MINIOS ARCEOS process exit pid=12 status=0
MINIOS ARCEOS process waited parent=9 child=12 status=0
[shell] stage=0 child=12 exit=0
mini-os> shutdown
MINIOS ARCEOS process exit pid=9 status=0
MINIOS ARCEOS shell stopped status=0
'''


class ShellSession(unittest.TestCase):
    def test_user_command(self):
        verify(TRANSCRIPT, COMMANDS)

    def test_requires_fork_exec_exit_wait_for_the_same_child(self):
        for old, new in [
            ('fork parent=9', 'fork parent=7'), ('exec committed pid=12', 'exec committed pid=2'),
            ('waited parent=9 child=12', 'waited parent=9 child=13'),
            ('exit pid=12 status=0', 'exit pid=12 status=1'),
            ('[shell] stage=0 child=12 exit=0', '[shell] stage=0 child=2 exit=0'),
        ]:
            with self.subTest(old=old), self.assertRaises(AssertionError):
                verify(TRANSCRIPT.replace(old, new), COMMANDS)

    def test_rejects_wait_before_exit(self):
        a = 'MINIOS ARCEOS process exit pid=12 status=0'
        b = 'MINIOS ARCEOS process waited parent=9 child=12 status=0'
        with self.assertRaises(AssertionError):
            verify(TRANSCRIPT.replace(a + '\n' + b, b + '\n' + a), COMMANDS)

    def test_results_belong_to_their_command(self):
        with self.assertRaises(AssertionError):
            verify(TRANSCRIPT.replace('sum=42\n','').replace('mini-os> shutdown', 'mini-os> shutdown\nsum=42'), COMMANDS)
