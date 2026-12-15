import unittest

from timer_acceptance import verify_timers


def trace(mode='cow'):
    rows = ['MINIOS ARCEOS process launch case=io-init pid=9']
    for iteration, deadline in enumerate([1000000100, 2000001000]):
        ids = [9] + list(range(11 + iteration * 10, 18 + iteration * 10))
        rows.append(f'USER timers round={iteration}')
        for parent, child in zip(ids, ids[1:]):
            rows.append(f'MINIOS ARCEOS process fork parent={parent} child={child} mode={mode}')
            rows.append(f'MINIOS ARCEOS process parked parent={parent} target={child}')
        rows.extend([
            f'MINIOS ARCEOS process fork-rejected parent={ids[-1]} error=-11 slots=8',
            f'USER timers gate=7 deadline={deadline}',
            f'USER timers leaf={ids[-1]} parked=7 observed={deadline-800000000} end={deadline+8} timeout=-110 mask=127',
        ])
        for level in reversed(range(7)):
            parent, child = ids[level:level+2]
            rows.extend([
                f'MINIOS ARCEOS process exit pid={child} status={81+level}',
                f'MINIOS ARCEOS process waited parent={parent} child={child} status={81+level}',
                f'USER timers parent={parent} child={child} end={deadline+level} timeout=-110 kept=12345 code={81+level}',
            ])
        rows.append(f'USER timers stable round={iteration} tasks=1 pages=501 heap=17000 data=14 tables=4')
    return '\n'.join(rows + ['MINIOS ARCEOS process exit pid=9 status=0', 'MINIOS ARCEOS io-init stopped status=0'])


class TimerEvidence(unittest.TestCase):
    def test_queue_warmup_is_outside_the_test(self):
        launch = 'MINIOS ARCEOS process launch case=io-queue-warmup pid=4\n'
        verify_timers(launch + trace())
        with self.assertRaises(ValueError):
            verify_timers(launch + 'USER timers round=0 deadline=1\n' + trace())

    def test_all_slots(self):
        for mode in ['cow', 'eager']:
            self.assertEqual(verify_timers(trace(mode), mode)['parents'], 7)

    def test_early_exit_incomplete_registration_and_lost_status(self):
        for old, new in [('gate=7', 'gate=6'), ('parked=7', 'parked=6'), ('observed=200000100', 'observed=1000000100'),
                         ('end=1000000100 ', 'end=1000000099 '), ('end=1000000108 ', 'end=1000000098 '),
                         ('mask=127', 'mask=126'), ('kept=12345', 'kept=81'), ('code=87', 'code=86'),
                         ('parent=9 child=11', 'parent=9 child=21'), ('error=-11', 'error=0'),
                         ('heap=17000', 'heap=16988'), ('tasks=1', 'tasks=2')]:
            with self.subTest(old=old), self.assertRaises(ValueError):
                verify_timers(trace().replace(old, new, 1))

    def test_lifecycle_must_be_complete_in_each_round(self):
        rows = trace().splitlines()
        for i, row in enumerate(rows):
            if 'process parked' in row:
                continue
            for replacement in [[], [row, row]]:
                with self.subTest(i=i), self.assertRaises(ValueError):
                    verify_timers('\n'.join(rows[:i] + replacement + rows[i+1:]))
        with self.assertRaises(ValueError):
            verify_timers(trace() + '\nUSER PANIC')
