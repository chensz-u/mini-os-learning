import unittest

from shared_audit import verify

BOOT = 'MINIOS ARCEOS process launch case=io-init pid=21'
END = 'MINIOS ARCEOS process exit pid=21 status=0\nMINIOS ARCEOS io-init stopped status=0'
REBOOT = 'USER shared reboot first=ZQDEU middle=Y tail=XK size=8198 padding=0'
WRITE = """USER shared alias value=A private=P readonly=-13 truncate=-16 gap=-12
MINIOS ARCEOS disk error op=write sector=456 errno=-5
USER shared sync failure=-5 retry=0 value=A
USER shared cursor=Q fd-to-map=Q size=8198
MINIOS ARCEOS process fork parent=21 child=23 mode=cow
USER shared parent child=23 live=CX sync=ZC
USER shared child pid=23 seen=Z wrote=Y
MINIOS ARCEOS process exit pid=23 status=43
MINIOS ARCEOS process waited parent=21 child=23 status=43
USER shared joined pid=23 status=43 observed=Y
USER shared copyout=K closed=2 discard=D gap=-12
MINIOS ARCEOS process fork parent=21 child=26 mode=cow
MINIOS ARCEOS exec rejected pid=26 error=-2
USER shared exec pid=26 retained=E rejected=-2
MINIOS ARCEOS exec committed pid=26 api=1008 old_root=0x9000 new_root=0xa000 argc=2 entry=0x13000 sp=0x7ffff0
USER shared replaced pid=26 bytes=ZQDE
MINIOS ARCEOS process exit pid=26 status=44
MINIOS ARCEOS process waited parent=21 child=26 status=44
USER shared exec-wait pid=26 status=44
USER shared rollback eof=-5 resident=00 before=[7, 28, 3, 2] after=[7, 28, 3, 2]
USER shared baseline values=[7, 24, 3, 2, 45, 6]"""
WRITE += ''.join(f'\nUSER shared restored round={i} values=[7, 24, 3, 2, 45, 6]' for i in range(1, 9))
WRITE += '\nUSER shared committed first=ZQDEU middle=Y tail=XK size=8198'


def check(body, phase='write', mode='cow'):
    return verify('\n'.join([BOOT, body, END]), phase, mode, 456)


class SharedEvidence(unittest.TestCase):
    def test_complete(self):
        check(WRITE)
        check(WRITE.replace('mode=cow', 'mode=eager'), mode='eager')
        check(REBOOT, 'reboot')

    def test_reject_false_success(self):
        rows = WRITE.splitlines()
        for changed in [WRITE.replace('retry=0', 'retry=-5'), WRITE.replace('seen=Z', 'seen=A'),
                        WRITE.replace('pid=23 seen=', 'pid=26 seen='), WRITE.replace('mode=cow', 'mode=eager'),
                        WRITE.replace('new_root=0xa000', 'new_root=0x9000'),
                        WRITE.replace('after=[7, 28', 'after=[7, 60'),
                        WRITE.replace('24, 3', '25, 3', 1), WRITE.replace('round=4', 'round=5'),
                        WRITE.replace('op=write', 'op=read'), WRITE.replace('456', '457'),
                        '\n'.join([rows[1], rows[0], *rows[2:]]), WRITE + '\n' + rows[-1], REBOOT]:
            with self.subTest(change=changed[:100]), self.assertRaises((ValueError, AssertionError)):
                check(changed)
        for i in range(len(rows)):
            with self.subTest(removed=i), self.assertRaises((ValueError, AssertionError)):
                check('\n'.join(rows[:i]+rows[i+1:]))

    def test_reboot_requires_disk_bytes(self):
        for changed in ['', REBOOT.replace('tail=XK', 'tail=X0'), REBOOT.replace('padding=0', 'padding=42'),
                        REBOOT.replace('8198', '8199'), REBOOT+'\n'+REBOOT]:
            with self.subTest(reboot=changed), self.assertRaises((ValueError, AssertionError)):
                check(changed, 'reboot')
