import unittest

from mmap_acceptance import verify_mmap as verify


def verify_mmap(log):
    return verify(log, 7641)


def serial():
    # No "parked" requirement. A child can finish before its parent's wait.
    lines = [
        "MINIOS ARCEOS process launch case=io-init pid=8",
        "USER mmap anon reserved=3 touched=2 released=2",
        "USER mmap zero leaves=64 physical=1",
        "USER mmap zero store=71 copyout=pq physical=4 survivor=72 refault=0 released=64",
        "USER mmap ranges invalid=15 collision=-22 split=10/0/12 reuse=1",
        "USER mmap file offset=4096 cursor=A private=P disk=B tail=t/0 pins=1 fds=0",
        "MINIOS ARCEOS process fork parent=8 child=11 mode=cow",
        "USER mmap child pid=11 private=C lazy=l/0",
        "MINIOS ARCEOS process exit pid=11 status=41",
        "MINIOS ARCEOS process waited parent=8 child=11 status=41",
        "USER mmap parent child=11 private=P lazy=t new=n reaped=41 pins=0",
        "USER mmap mixed zero=3 file=abc heap=0 lazy=1",
        "USER mmap copy eof=-5 published=0 same-fd=abc cursor=d wrapped=-5 kept=0 pipe=abcdef",
    ]
    for pid, case, addr, operation, status in (
        (12, 'cold-ro', '0x30000', 'write', -11),
        (13, 'hot-ro', '0x30000', 'write', -11),
        (14, 'eof', '0x31000', 'read', -7),
        (15, 'removed', '0x30000', 'read', -11),
    ):
        lines += [
            f"USER mmap fault case={case} address={addr}",
            f"MINIOS ARCEOS process fork parent=8 child={pid} mode=cow",
            f"MINIOS ARCEOS process parked parent=8 target={pid}",
            f"MINIOS ARCEOS user fault pid={pid} access={operation} address={addr} status={status}",
            f"MINIOS ARCEOS process exit pid={pid} status={status}",
            f"MINIOS ARCEOS process waited parent=8 child={pid} status={status}",
            f"USER mmap resumed case={case} pid={pid} status={status}",
        ]
    count = "pages=200 heap=7900 data=7 tables=4 blocks=482 inodes=33"
    lines += [
        "MINIOS ARCEOS process fork parent=8 child=17 mode=cow",
        "USER mmap protect child=17 middle=22",
        "MINIOS ARCEOS process exit pid=17 status=43",
        "MINIOS ARCEOS process waited parent=8 child=17 status=43",
        "USER mmap fault case=protect address=0x30000",
        "MINIOS ARCEOS process fork parent=8 child=18 mode=cow",
        "MINIOS ARCEOS user fault pid=18 access=write address=0x30000 status=-11",
        "MINIOS ARCEOS process exit pid=18 status=-11",
        "MINIOS ARCEOS process waited parent=8 child=18 status=-11",
        "USER mmap resumed case=protect pid=18 status=-11",
        "USER mmap protect parent=8 middle=b restored=a gap=-12 neighbors=12/34",
        "MINIOS ARCEOS process fork parent=8 child=16 mode=cow",
        "MINIOS ARCEOS exec rejected pid=16 error=-2",
        "USER mmap exec pid=16 rejected=-2 byte=e",
        "MINIOS ARCEOS exec committed pid=16 api=1008 old_root=0x3000 new_root=0x6000 argc=2 entry=0x1034 sp=0x7fffd0",
        "USER mmap replaced pid=16 old=-14 pins=0",
        "MINIOS ARCEOS process exit pid=16 status=42",
        "MINIOS ARCEOS process waited parent=8 child=16 status=42",
        "USER mmap console eof=-5 emitted=0 published=0",
        "MINIOS ARCEOS process fork parent=8 child=20 mode=cow",
        "USER mmap discard child=20 reloaded=0/f",
        "MINIOS ARCEOS process exit pid=20 status=44",
        "MINIOS ARCEOS process waited parent=8 child=20 status=44",
        "USER mmap discard parent=8 residency=000/101/000 private=73/P alias=0/1 cross=001/111 gap=-12",
        "USER mmap fault case=io address=0x30000",
        "MINIOS ARCEOS process fork parent=8 child=19 mode=cow",
        "MINIOS ARCEOS disk error op=read sector=7641 errno=-5",
        "MINIOS ARCEOS user fault pid=19 access=read address=0x30000 status=-7",
        "MINIOS ARCEOS process exit pid=19 status=-7",
        "MINIOS ARCEOS process waited parent=8 child=19 status=-7",
        "USER mmap resumed case=io pid=19 status=-7",
        "USER mmap io retry=7f454c46 released=1",
        f"USER mmap baseline {count}",
        *(f"USER mmap restored round={i} {count}" for i in range(1, 9)),
        "MINIOS ARCEOS process exit pid=8 status=0",
        "MINIOS ARCEOS io-init stopped status=0",
    ]
    return '\n'.join(lines)


class MappingTests(unittest.TestCase):
    def test_mapped_children_and_restore(self):
        verify_mmap(serial())

    def test_wrong_copy_or_private_data(self):
        for old, new in [('leaves=64 physical=1', 'leaves=64 physical=64'),
                         ('published=0', 'published=1'), ('private=C', 'private=P'),
                         ('new=n', 'new=P'), ('pins=0', 'pins=1'), ('disk=B', 'disk=P')]:
            with self.subTest(field=old), self.assertRaises(ValueError):
                verify_mmap(serial().replace(old, new, 1))

    def test_correlates_address_pid_status_and_event_order(self):
        for old, new in [('fault pid=13', 'fault pid=12'),
                         ('address=0x31000 status=-7', 'address=0x30000 status=-7'),
                         ('exit pid=14 status=-7', 'exit pid=14 status=-70'),
                         ('new_root=0x6000', 'new_root=0x3000')]:
            with self.subTest(field=old), self.assertRaises(ValueError):
                verify_mmap(serial().replace(old, new, 1))
        rows = serial().splitlines()
        i = next(i for i, s in enumerate(rows) if 'fault pid=14' in s)
        rows[i], rows[i+1] = rows[i+1], rows[i]
        with self.assertRaises(ValueError):
            verify_mmap('\n'.join(rows))

    def test_permission_and_console_boundaries(self):
        for old, new in [('wrapped=-5', 'wrapped=3'), ('kept=0', 'kept=97'),
                         ('heap=0 lazy=1', 'heap=1 lazy=2'), ('cross=001/111', 'cross=111/111'),
                         ('middle=22', 'middle=98'), ('gap=-12', 'gap=0'),
                         ('residency=000/101/000', 'residency=000/101/001'),
                         ('sector=7641', 'sector=7642'), ('retry=7f454c46', 'retry=00000000'),
                         ('USER mmap console', '#' * 256 + '\nUSER mmap console')]:
            with self.subTest(field=old), self.assertRaises(ValueError):
                verify_mmap(serial().replace(old, new, 1))

    def test_repeat_bounds_and_resource_drift(self):
        for old, new in [('round=8', 'round=9'), ('round=4', 'round=3'),
                         ('tables=4', 'tables=5'), ('heap=7900', 'heap=7899'),
                         ('blocks=482', 'blocks=481'), ('inodes=33', 'inodes=32')]:
            with self.subTest(field=old), self.assertRaises(ValueError):
                verify_mmap(serial().replace(old, new, 1))
