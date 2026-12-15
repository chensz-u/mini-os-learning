import unittest

from shared_audit import verify, inspect_sectors
from disk_device import error_rule

BOOT = 'MINIOS ARCEOS process launch case=io-init pid=21'
END = 'MINIOS ARCEOS process exit pid=21 status=0\nMINIOS ARCEOS io-init stopped status=0'
REBOOT = 'USER shared reboot first=ZQDEU middle=Y tail=XK size=8198 padding=0'
WRITE = """USER shared anonymous zero=0 file-fd=-22 msync=-22 mixed=-22 file-word=-22
USER shared alias value=A private=P readonly=-13 truncate=-16 gap=-12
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
                        WRITE.replace('mixed=-22', 'mixed=0'), WRITE.replace('file-word=-22', 'file-word=1'),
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

SYNC = """MINIOS ARCEOS disk error op=write sector=456 errno=-5
USER sync failed-write errno=-5 mapped=70 read=[70, 68, 76, 70]
MINIOS ARCEOS disk error op=flush errno=-5
USER sync barrier=-5 retry=0 cursor=a data=FDLF
MINIOS ARCEOS process fork parent=21 child=23 mode=cow
USER sync child=23 dirty=3 unrelated=2 fd-reused=1
MINIOS ARCEOS disk error op=write sector=464 errno=-5
USER sync partial child=23 page=1 result=-5
USER sync checkpoint child=23 retry=0 probe=ready
USER sync child=23 after-barrier=Z,Y,!
MINIOS ARCEOS disk error op=write sector=400 errno=-5
MINIOS ARCEOS exit writeback pid=23 error=-5
MINIOS ARCEOS process exit pid=23 status=45
MINIOS ARCEOS process waited parent=21 child=23 status=45
USER sync anon-unmap=0 absent=-12 delayed=-5 retry=0
USER sync exit-error=-5 retry=0 observed=[70, 68, 72, 90]
USER sync joined child=23 status=45 cursor=a"""
REOPEN = 'USER sync reboot sample=FDHZ,CYld,Tndin! foreign=!ELF,Follow size=8198'


def sync_check(body, phase='write'):
    return verify('\n'.join([BOOT, body, END]), phase, 'cow', 456, second=464, foreign=400)


class SyncEvidence(unittest.TestCase):
    def test_injection_selects_operation_as_well_as_event(self):
        for event, operation in [('write_aio', 'write'), ('read_aio', 'read'), ('flush_to_disk', 'flush')]:
            with self.subTest(event=event):
                self.assertIn(f'iotype = "{operation}"', error_rule(event).splitlines())

    def test_sync_write_then_reboot(self):
        sync_check(SYNC)
        sync_check(REOPEN, 'reboot')

    def test_sync_protocol(self):
        rows = SYNC.splitlines()
        for changed in [SYNC.replace('mapped=70', 'mapped=127'), SYNC.replace('sector=464', 'sector=456'),
                        SYNC.replace('op=write sector=464', 'op=read sector=464'),
                        SYNC.replace('checkpoint child=23', 'checkpoint child=21'),
                        SYNC.replace('observed=[70, 68, 72, 90]', 'observed=[70, 68, 72, 70]'),
                        SYNC.replace('anon-unmap=0', 'anon-unmap=-5'),
                        SYNC.replace('absent=-12', 'absent=0'),
                        SYNC.replace('delayed=-5', 'delayed=0'),
                        SYNC.replace('writeback pid=23', 'writeback pid=21'),
                        SYNC.replace('retry=0', 'retry=-5'), SYNC.replace('cursor=a', 'cursor=b'),
                        SYNC + '\n' + rows[-1], '\n'.join(rows[:6] + [rows[7], rows[6]] + rows[8:]),
                        SYNC + '\nMINIOS ARCEOS disk state=aborted', SYNC + '\nUSER PANIC']:
            with self.subTest(change=changed), self.assertRaises(AssertionError):
                sync_check(changed)
        for i in range(len(rows)):
            with self.subTest(removed=i), self.assertRaises(AssertionError):
                sync_check('\n'.join(rows[:i] + rows[i+1:]))
        for changed in [REOPEN.replace('FDHZ', 'FDSZ'), REOPEN.replace('!ELF', 'XELF'),
                        REOPEN.replace('Follow', 'follow'), REOPEN + '\n' + REOPEN]:
            with self.assertRaises(AssertionError):
                sync_check(changed, 'reboot')

    def test_live_file_and_unrelated_page(self):
        import tempfile
        from pathlib import Path

        content = b'FDHF' + b'a' * 508 + b'Cold' + b'b' * 508
        content += b'Tnding'.ljust(512, b'\0') + b'\x7fELF' + b'c' * 508
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'disk'
            path.write_bytes(content)
            inspect_sectors(path, range(4))
            for offset in [2, 512, 1024, 1536]:
                path.write_bytes(content[:offset] + b'!' + content[offset+1:])
                with self.subTest(offset=offset), self.assertRaises(AssertionError):
                    inspect_sectors(path, range(4))
