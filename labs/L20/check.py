"""Exercise the student's plan, never open a disk image."""
import runpy
import sys
import unittest

plan = runpy.run_path(sys.argv[1])['plan']


class Recovery(unittest.TestCase):
    def test_no_marker_ignores_old_payload(self):
        for ro in (False, True):
            self.assertEqual(plan(None, [5122, 0], False, ro), [])

    def test_marker_must_describe_complete_bounded_log(self):
        for n, ids in [(0, []), (1, []), (2, [4097]), (1, [4100, 4120]),
                       (2305, list(range(4097, 6402)))]:
            self.assertEqual(plan(n, ids, True, False), -5)

    def test_read_only_cannot_replay(self):
        self.assertEqual(plan(1, [5122], True, True), -30)
        self.assertEqual(plan(1, [5122], False, True), -30)
        self.assertEqual(plan(0, [], False, True), -5)

    def test_late_damage_prevents_even_the_first_write(self):
        self.assertEqual(plan(3, [4097, 5122, 4098], False, False), -5)
        for bad in (-1, 1, 2, 20, 4095, 4096, 69632, 5122, 0):
            self.assertEqual(plan(3, [5122, 0, bad], True, False), -5)

    def test_control_and_both_mutable_boundaries_keep_log_order(self):
        ids = [69631, 0, 4097]
        self.assertEqual(plan(3, ids, True, False),
                         [69631, 0, 4097, 'flush', 'clear', 'flush'])
        self.assertEqual(ids, [69631, 0, 4097])

    def test_full_log_is_legal(self):
        ids = list(range(4097, 6401))
        self.assertEqual(plan(2304, ids, True, False), ids + ['flush', 'clear', 'flush'])

    def test_reboot_after_each_action(self):
        # Writes become durable on flush. Lose everything else at a cut.
        ids = [8300, 4097, 5122]
        updated = {i: 'new' for i in ids}

        def apply(stable, actions):
            cache = {}
            for op in actions:
                if op == 'clear':
                    cache[1] = False
                elif op == 'flush':
                    stable.update(cache)
                    cache.clear()
                else:
                    cache[op] = updated[op]

        actions = plan(len(ids), ids, True, False)
        for cut in range(len(actions) + 1):
            stable = {1: True, **{i: 'old' for i in ids}}
            apply(stable, actions[:cut])
            if not stable[1]:
                self.assertTrue(all(stable[i] == 'new' for i in ids))
            marker = len(ids) if stable[1] else None
            apply(stable, plan(marker, ids, True, False))
            self.assertEqual(stable, {1: False, **updated})


if __name__ == '__main__':
    unittest.main(argv=[sys.argv[0]], verbosity=2)
