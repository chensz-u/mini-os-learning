import unittest

from ipc_acceptance import verify_ipc


# Three distinct children. All their wait records coexist before the first wait.
BEGIN = """MINIOS ARCEOS process launch case=io-init pid=17
MINIOS ARCEOS process fork parent=17 child=22 mode=cow
USER ipc touched pid=22 pages=64 data=83 tables=9
MINIOS ARCEOS process exit pid=22 status=51
USER ipc zombie pid=22 tasks=2 data=18/18 tables=4/4
MINIOS ARCEOS process fork parent=17 child=23 mode=cow
USER ipc touched pid=23 pages=64 data=83 tables=9
MINIOS ARCEOS user fault pid=23 access=write address=0x710000 status=-11
MINIOS ARCEOS process exit pid=23 status=-11
USER ipc zombie pid=23 tasks=3 data=18/18 tables=4/4
MINIOS ARCEOS process fork parent=17 child=24 mode=cow
USER ipc touched pid=24 pages=64 data=83 tables=9
MINIOS ARCEOS process exit pid=24 status=53
USER ipc zombie pid=24 tasks=4 data=18/18 tables=4/4
MINIOS ARCEOS process wait-rejected parent=17 target=22 error=-14
MINIOS ARCEOS process waited parent=17 child=24 status=53
MINIOS ARCEOS process waited parent=17 child=22 status=51
MINIOS ARCEOS process waited parent=17 child=23 status=-11
USER ipc retired count=3 bad-status=-14 tasks=1 copies=0 reused=1
"""
END = """MINIOS ARCEOS process exit pid=17 status=0
MINIOS ARCEOS io-init stopped status=0
"""
EXCHANGE = """MINIOS ARCEOS process fork parent=17 child=25 mode=cow
USER ipc sent pid=25 hot=C private=c dropped=2 replacement=X
USER ipc received child=25 hot=C private=p bytes=abcdef ro=-14 pending=q wrote=E
USER ipc reply pid=25 cold=E refault=d private=c wrote=B
MINIOS ARCEOS process exit pid=25 status=54
MINIOS ARCEOS process waited parent=17 child=25 status=54
USER ipc released child=25 peer=B data=17/23/21/17 reuse=0
USER ipc invalid=4 no-space=-12
"""
REPLACE = """MINIOS ARCEOS process fork parent=17 child=26 mode=cow
MINIOS ARCEOS exec rejected pid=26 error=-2
USER ipc exec pid=26 rejected=-2 retained=K
MINIOS ARCEOS exec committed pid=26 api=1008 old_root=0x801000 new_root=0x802000 argc=2 entry=0x10000 sp=0x7fffd0
USER ipc exec detached=26 waiter=-32 ack=R
USER ipc replaced pid=26 old=-14 fresh=0 wrote=N
MINIOS ARCEOS process exit pid=26 status=56
MINIOS ARCEOS process waited parent=17 child=26 status=56
USER ipc exec joined child=26 observed=K
"""


WORDS = """USER ipc compare mismatch=-11
USER ipc word invalid=6 missing=-14 alone=-32 early=0 cold=3
MINIOS ARCEOS process fork parent=17 child=27 mode=cow
MINIOS ARCEOS process fork parent=17 child=28 mode=cow
USER ipc word blocked=27,28 batch=2 neighbors=0 value=2147483655
MINIOS ARCEOS process exit pid=28 status=61
MINIOS ARCEOS process waited parent=17 child=28 status=61
USER ipc word first=28 pending=27 count=1 still-blocked=1
MINIOS ARCEOS process exit pid=27 status=61
MINIOS ARCEOS process waited parent=17 child=27 status=61
USER ipc word last=27 count=1 duplicate=0
MINIOS ARCEOS process fork parent=17 child=29 mode=cow
MINIOS ARCEOS process exit pid=29 status=62
MINIOS ARCEOS process waited parent=17 child=29 status=62
USER ipc word detached=29 unmapped=-32 replacement=0
MINIOS ARCEOS process fork parent=17 child=53 mode=cow
MINIOS ARCEOS process exit pid=53 status=63
MINIOS ARCEOS process waited parent=17 child=53 status=63
USER ipc word detached=53 exited=-32
MINIOS ARCEOS process fork parent=17 child=54 mode=cow
MINIOS ARCEOS process fork parent=17 child=55 mode=cow
MINIOS ARCEOS process exit pid=55 status=66
MINIOS ARCEOS process waited parent=17 child=55 status=66
USER ipc fifo registered=55,54 first=55 status=66
MINIOS ARCEOS process exit pid=54 status=66
MINIOS ARCEOS process waited parent=17 child=54 status=66
USER ipc timed mismatch=-11 alone=-32 invalid=4 cold=1
MINIOS ARCEOS process fork parent=17 child=56 mode=cow
MINIOS ARCEOS process fork parent=17 child=57 mode=cow
USER ipc idle pid=57 peers=2 start=901 deadline=40000901 end=40001791 timeout=-110 retry=-110
MINIOS ARCEOS process exit pid=57 status=67
MINIOS ARCEOS process waited parent=17 child=57 status=67
MINIOS ARCEOS process exit pid=56 status=68
MINIOS ARCEOS process waited parent=17 child=56 status=68
USER ipc timed early=56 count=1 stale=0 cold=1
MINIOS ARCEOS process fork parent=17 child=58 mode=cow
MINIOS ARCEOS process exit pid=58 status=69
MINIOS ARCEOS process waited parent=17 child=58 status=69
USER ipc timed detached=58 wait=-32
MINIOS ARCEOS process fork parent=17 child=59 mode=cow
MINIOS ARCEOS process fork parent=17 child=60 mode=cow
MINIOS ARCEOS process exit pid=60 status=73
USER ipc join target=59 other=60 elapsed_ns=40000000 timeout=-110 status=12345 poll=-11
MINIOS ARCEOS process wait-rejected parent=17 target=60 error=-14
MINIOS ARCEOS process waited parent=17 child=60 status=73
USER ipc join any=60 status=73 expired=-110 kept=73
USER ipc join observed parent=17 child=59
MINIOS ARCEOS process exit pid=59 status=72
MINIOS ARCEOS process waited parent=17 child=59 status=72
USER ipc join retry=59 status=72 duplicate=-10 kept=72 invalid=-22
"""


def relay():
    rows = []
    for i in range(9):
        parent, leaf = 30 + 2*i, 31 + 2*i
        code = 16909056 + i
        rows.extend([
            f'MINIOS ARCEOS process fork parent=17 child={parent} mode=cow',
            f'MINIOS ARCEOS process fork parent={parent} child={leaf} mode=cow',
            f'MINIOS ARCEOS process exit pid={leaf} status={code}',
            f'MINIOS ARCEOS process wait-rejected parent={parent} target={leaf} error=-14',
            f'MINIOS ARCEOS process waited parent={parent} child={leaf} status={code}',
            f'MINIOS ARCEOS process exit pid={parent} status=55',
            f'MINIOS ARCEOS process waited parent=17 child={parent} status=55',
            f'USER ipc relay round={i} child={parent} byte={100+i} status={code} signaled=1 cold=2 released=2',
        ])
        tag = f'stable round={i}' if i else 'baseline'
        rows.append(f'USER ipc {tag} pages=512 heap=8500 data=17 tables=4')
    return '\n'.join(rows) + '\n'


ORPHAN = """MINIOS ARCEOS process fork parent=17 child=61 mode=cow
MINIOS ARCEOS process fork parent=61 child=62 mode=cow
USER ipc owner=61 blocked=62 address=0x712000
MINIOS ARCEOS user fault pid=61 access=write address=0x712000 status=-11
MINIOS ARCEOS process exit pid=61 status=-11
USER ipc orphan=62 parent=0 wait=-32 cold=1 value=77
MINIOS ARCEOS process exit pid=62 status=65
MINIOS ARCEOS process orphan-reaped pid=62 status=65
MINIOS ARCEOS process waited parent=17 child=61 status=-11
USER ipc fault-detach tasks=1 pages=512 heap=8500 data=17 tables=4
"""
DEADLINES = (
    'MINIOS ARCEOS process fork parent=17 child=70 mode=cow\n'
    + ''.join(f'USER ipc cycle={i} worker=70 ack={i + 1} elapsed_ns={(i+1) * 51_000_000} '
              'pages=533 heap=8900 data=24 tables=8\n' for i in range(9))
    + 'USER ipc joins=9 worker=70 status=12345 min_ns=10000000\n'
      'MINIOS ARCEOS process exit pid=70 status=70\n'
      'MINIOS ARCEOS process waited parent=17 child=70 status=70\n'
      'USER ipc cycles=8 stale=0 tasks=1 pages=512 heap=8500 data=17 tables=4\n'
)
OK = BEGIN + EXCHANGE + REPLACE + WORDS + relay() + ORPHAN + DEADLINES + END


class IpcEvidence(unittest.TestCase):
    def test_waitable_without_memory(self):
        self.assertEqual(verify_ipc(OK)['baseline'], (18, 4))
        self.assertEqual(verify_ipc(OK.replace('mode=cow', 'mode=eager').replace('reused=1', 'reused=0'),
                                    'eager')['mode'], 'eager')

    def test_deadline_cannot_fire_early_or_consume_a_wake(self):
        for old, new in [('peers=2', 'peers=1'), ('pid=57 peers=', 'pid=56 peers='),
                         ('end=40001791', 'end=40000900'), ('deadline=40000901', 'deadline=901'),
                         ('timeout=-110', 'timeout=0'), ('retry=-110', 'retry=-32'),
                         ('early=56', 'early=57'), ('stale=0', 'stale=1'),
                         ('detached=58 wait=-32', 'detached=58 wait=-110')]:
            with self.subTest(old=old), self.assertRaises(ValueError):
                verify_ipc(OK.replace(old, new, 1))

    def test_join_timeout_preserves_status_and_sibling(self):
        for old, new in [('target=59 other=60', 'target=60 other=59'), ('elapsed_ns=40000000 ', 'elapsed_ns=39999999 '),
                         ('status=12345', 'status=0'), ('any=60', 'any=59'), ('kept=73', 'kept=0'),
                         ('observed parent=17 child=59', 'observed parent=17 child=60'),
                         ('retry=59', 'retry=60'), ('duplicate=-10', 'duplicate=0')]:
            with self.subTest(old=old), self.assertRaises(ValueError):
                verify_ipc(OK.replace(old, new))

    def test_wait_during_orphan_collection(self):
        rows = ORPHAN.splitlines(keepends=True)
        rows[7], rows[8] = rows[8], rows[7]
        self.assertEqual(verify_ipc(OK.replace(ORPHAN, ''.join(rows)))['children'], 37)

    def test_orphan_after_last_writer_fault(self):
        for old, new in [('blocked=62', 'blocked=17'), ('write address=0x712000', 'write address=0x710000'),
                         ('orphan=62', 'orphan=61'), ('parent=0 wait=-32', 'parent=61 wait=-32'),
                         ('wait=-32', 'wait=0'), ('cold=1', 'cold=0'), ('value=77', 'value=0'),
                         ('orphan-reaped pid=62', 'orphan-reaped pid=61'), ('heap=8500', 'heap=8800')]:
            with self.subTest(old=old), self.assertRaises(ValueError):
                verify_ipc(OK.replace(ORPHAN, ORPHAN.replace(old, new, 1)))

    def test_deadline_rearm_and_resource_accounting(self):
        for old, new in [('cycle=1 ', 'cycle=2 '), ('worker=70', 'worker=71'),
                         ('ack=7 ', 'ack=8 '), ('elapsed_ns=51000000', 'elapsed_ns=49999999'),
                         ('joins=9', 'joins=8'), ('min_ns=10000000', 'min_ns=9999999'),
                         ('heap=8900', 'heap=8920'), ('cycles=8 stale=0', 'cycles=8 stale=1'),
                         ('tasks=1 pages=512', 'tasks=1 pages=513')]:
            with self.subTest(old=old), self.assertRaises(ValueError):
                verify_ipc(OK.replace(DEADLINES, DEADLINES.replace(old, new, 1)))
        with self.assertRaises(ValueError):
            verify_ipc(OK, deadline_rounds=128)

    def test_bad_retirement(self):
        for old, new in [('18/18', '18/19'), ('4/4', '4/5'), ('4/4', '5/5'),
                         ('data=83', 'data=18'), ('zombie pid=23', 'zombie pid=22'),
                         ('fault pid=23', 'fault pid=22'), ('target=22', 'target=23'),
                         ('waited parent=17 child=24', 'waited parent=17 child=22'),
                         ('tasks=4', 'tasks=3'), ('reused=1', 'reused=0'),
                         ('copies=0', 'copies=1'), ('mode=cow', 'mode=eager')]:
            with self.subTest(old=old, new=new), self.assertRaises(ValueError):
                verify_ipc(OK.replace(old, new, 1))

    def test_missing_or_crossed_alias(self):
        for old, new in [('bytes=abcdef', 'bytes=ABCDEF'), ('wrote=E', 'wrote=D'),
                         ('pending=q', 'pending=x'), ('cold=E', 'cold=0'),
                         ('received child=25', 'received child=23'), ('peer=B', 'peer=D'),
                         ('17/23/21/17', '17/23/23/17'), ('17/23/21/17', '17/23/21/18'),
                         ('replacement=X', 'replacement=a')]:
            with self.subTest(old=old), self.assertRaises(ValueError):
                verify_ipc(OK.replace(old, new, 1))

    def test_word_peer_identity_and_wake_limit(self):
        for old, new in [('registered=55,54', 'registered=54,55'), ('first=55', 'first=54'),
                         ('neighbors=0', 'neighbors=1'), ('batch=2', 'batch=1'), ('blocked=27,28', 'blocked=27,27'),
                         ('pending=27', 'pending=28'), ('count=1', 'count=2'), ('still-blocked=1', 'still-blocked=0'),
                         ('mismatch=-11', 'mismatch=0'), ('unmapped=-32', 'unmapped=0'),
                         ('replacement=0', 'replacement=1'), ('exited=-32', 'exited=0'),
                         ('pid=28 status=61', 'pid=17 status=61')]:
            with self.subTest(old=old), self.assertRaises(ValueError):
                verify_ipc(OK.replace(old, new, 1))

    def test_exec_and_grandchild_status(self):
        for old, new in [('new_root=0x802000', 'new_root=0x801000'), ('retained=K', 'retained=N'),
                         ('observed=K', 'observed=N'), ('waiter=-32', 'waiter=0'), ('parent=30 child=31', 'parent=17 child=31'),
                         ('target=31', 'target=30'), ('round=0 child=30', 'round=1 child=32'),
                         ('byte=101', 'byte=102'), ('heap=8500', 'heap=8501'), ('cold=2', 'cold=1'), ('signaled=1', 'signaled=0')]:
            with self.subTest(old=old), self.assertRaises(ValueError):
                verify_ipc(OK.replace(old, new, 1))

    def test_missing_duplicated_or_out_of_order(self):
        rows = OK.splitlines()
        for index, row in enumerate(rows):
            for replace in ([], [row, row]):
                with self.subTest(index=index, replace=replace), self.assertRaises(ValueError):
                    verify_ipc('\n'.join(rows[:index] + replace + rows[index+1:]))
        rows[3], rows[4] = rows[4], rows[3]
        with self.assertRaises(ValueError):
            verify_ipc('\n'.join(rows))
        for event in ['USER PANIC', 'KERNEL PANIC', 'MINIOS ARCEOS disk error op=read errno=-5']:
            with self.assertRaises(ValueError):
                verify_ipc(OK + event)
