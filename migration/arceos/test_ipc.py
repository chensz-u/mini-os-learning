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
OK = BEGIN + END


class IpcEvidence(unittest.TestCase):
    def test_waitable_without_memory(self):
        self.assertEqual(verify_ipc(OK)['baseline'], (18, 4))
        self.assertEqual(verify_ipc(OK.replace('mode=cow', 'mode=eager').replace('reused=1', 'reused=0'),
                                    'eager')['mode'], 'eager')

    def test_bad_retirement(self):
        for old, new in [('18/18', '18/19'), ('4/4', '4/5'), ('4/4', '5/5'),
                         ('data=83', 'data=18'), ('zombie pid=23', 'zombie pid=22'),
                         ('fault pid=23', 'fault pid=22'), ('target=22', 'target=23'),
                         ('waited parent=17 child=24', 'waited parent=17 child=22'),
                         ('tasks=4', 'tasks=3'), ('reused=1', 'reused=0'),
                         ('copies=0', 'copies=1'), ('mode=cow', 'mode=eager')]:
            with self.subTest(old=old, new=new), self.assertRaises(ValueError):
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
