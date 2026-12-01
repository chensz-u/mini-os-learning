import unittest

from io_acceptance import verify_fault_owner


class FaultOwner(unittest.TestCase):
    def setUp(self):
        self.rows = [
            'MINIOS ARCEOS process fork parent=8 child=17 mode=cow',
            'USER pipe close-wake waiting round=1 kind=fault-owner pid=17',
            'MINIOS ARCEOS process fork parent=8 child=18 mode=cow',
            'USER pipe close-wake owner-start round=1 reader=17 owner=18',
            'MINIOS ARCEOS user trap pid=18 cause=2 pc=0x10000 value=0x0 status=-11',
            'MINIOS ARCEOS process exit pid=18 status=-11',
            'USER pipe close-wake resumed round=1 kind=fault-owner pid=17 result=0',
            'MINIOS ARCEOS process exit pid=17 status=0',
            'MINIOS ARCEOS process waited parent=8 child=18 status=-11',
            'MINIOS ARCEOS process waited parent=8 child=17 status=0',
            'USER pipe lifecycle event round=1 kind=fault-owner-eof reader=17 owner=18 result=0 reader-status=0 owner-status=-11',
        ]

    def test_matching_kernel_and_user_records(self):
        verify_fault_owner(self.rows, '8', 1)

    def test_missing_wait_wrong_child_and_wrong_cause(self):
        for index, replacement in ((1, ''), (3, self.rows[3].replace('owner=18', 'owner=7')),
                                   (4, self.rows[4].replace('cause=2 ', 'cause=20 ')),
                                   (8, self.rows[8].replace('child=18', 'child=17'))):
            rows = self.rows.copy()
            rows[index] = replacement
            with self.subTest(index=index), self.assertRaises(ValueError):
                verify_fault_owner(rows, '8', 1)

    def test_reader_cannot_resume_before_owner_exit(self):
        rows = self.rows.copy()
        rows[5], rows[6] = rows[6], rows[5]
        with self.assertRaises(ValueError):
            verify_fault_owner(rows, '8', 1)
