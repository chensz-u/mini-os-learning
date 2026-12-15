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

    def test_shared_memory_command_waits_for_its_writer(self):
        commands = ['vmstat share', 'shutdown']
        report = 'vmstat share initial=41 shared=42 private=41 second=7 resident=10/11 released=3'
        writer = ('MINIOS ARCEOS process fork parent=12 child=18 mode=cow\n'
                  'MINIOS ARCEOS process exit pid=18 status=42\n'
                  'MINIOS ARCEOS process waited parent=12 child=18 status=42')
        sample = TRANSCRIPT.replace('sum 19 23', commands[0]).replace('argc=3', 'argc=2')
        log = sample.replace('sum=42', writer + '\n' + report)
        verify(log, commands)
        for bad in [sample.replace('sum=42', report), log.replace('parent=12', 'parent=9'),
                    log.replace('pid=18', 'pid=19'), log.replace('status=42', 'status=1'),
                    log.replace('child=18', 'child=12').replace('pid=18', 'pid=12'),
                    log.replace('private=41', 'private=42'), log.replace('10/11', '11/11'),
                    log.replace(writer + '\n' + report, report + '\n' + writer),
                    log.replace(writer, writer + '\n' + writer)]:
            with self.subTest(log=bad), self.assertRaises(AssertionError):
                verify(bad, commands)

    def test_mailbox_result_follows_the_final_reply(self):
        commands = ['vmstat relay', 'shutdown']
        result = 'vmstat relay rounds=32 phase=64 sum=11440 released=1'
        writer = ('MINIOS ARCEOS process fork parent=12 child=24 mode=cow\n'
                  'MINIOS ARCEOS process exit pid=24 status=64\n'
                  'MINIOS ARCEOS process waited parent=12 child=24 status=64')
        log = TRANSCRIPT.replace('sum 19 23', commands[0]).replace('argc=3', 'argc=2')
        log = log.replace('sum=42', writer + '\n' + result)
        verify(log, commands)
        for old, new in [('phase=64', 'phase=63'), ('sum=11440', 'sum=11439'),
                         ('status=64', 'status=42'), ('parent=12 child=24', 'parent=9 child=24')]:
            with self.subTest(old=old), self.assertRaises(AssertionError):
                verify(log.replace(old, new), commands)

    def test_timed_word_reports_a_real_timeout_after_reaping_the_waiter(self):
        commands = ['vmstat wait 40', 'shutdown']
        result = 'vmstat wait ms=40 elapsed_ns=41305000 result=-110 (ETIMEDOUT) stale=0 released=1'
        waiter = ('MINIOS ARCEOS process fork parent=12 child=24 mode=cow\n'
                  'MINIOS ARCEOS process exit pid=24 status=71\n'
                  'MINIOS ARCEOS process waited parent=12 child=24 status=71')
        log = TRANSCRIPT.replace('sum 19 23', commands[0]).replace('sum=42', waiter + '\n' + result)
        verify(log, commands)
        verify(log.replace('41305000', '40000000'), commands)
        for old, new in [('41305000', '39999999'), ('ms=40', 'ms=4'), ('result=-110', 'result=0'),
                         ('stale=0', 'stale=1'), ('released=1', 'released=0'), ('status=71', 'status=1'),
                         ('parent=12 child=24', 'parent=8 child=24'), (result, ''), (waiter, ''),
                         (result, result + '\n' + result.replace('41305000', '52000000')),
                         (waiter + '\n' + result, result + '\n' + waiter)]:
            with self.subTest(old=old), self.assertRaises(AssertionError):
                verify(log.replace(old, new), commands)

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
