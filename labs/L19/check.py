"""Black-box acceptance for one student module, no disks or toolchain required."""
import importlib.util
import pathlib
import sys
import unittest

path = pathlib.Path(sys.argv[1]) if len(sys.argv) == 2 else pathlib.Path(__file__).with_name("starter.py")
spec = importlib.util.spec_from_file_location("student_ownership", path)
student = importlib.util.module_from_spec(spec)
spec.loader.exec_module(student)


class OwnershipTests(unittest.TestCase):
    def expect(self, start, count, allocated, claims, **errors):
        before = (allocated.copy(), claims.copy())
        expected = dict.fromkeys(["range", "free_reference", "duplicate", "unowned"], [])
        expected.update(errors)
        self.assertEqual(student.check_ownership(start, count, allocated, claims), expected)
        self.assertEqual((allocated, claims), before, "checker must not repair its inputs")

    def test_consistent_layout_includes_index_blocks(self):
        self.expect(100, 5, {100, 102, 104}, [104, 100, 102])

    def test_unreferenced_allocation_is_not_free_space(self):
        self.expect(100, 5, {100, 103}, [100], unowned=[103])

    def test_reference_to_free_bitmap_bit(self):
        self.expect(100, 5, {100}, [100, 102], free_reference=[102])

    def test_duplicates_are_not_hidden_by_set_conversion(self):
        self.expect(100, 5, {101, 104}, [104, 101, 104, 104, 101], duplicate=[101, 104])

    def test_both_range_boundaries(self):
        self.expect(100, 5, {100, 104}, [99, 100, 104, 105, 105], range=[99, 105])

    def test_independent_defects_are_all_reported(self):
        self.expect(100, 8, {100, 102, 104}, [109, 105, 103, 103, 100, 99],
                    range=[99, 109], free_reference=[103, 105], duplicate=[103], unowned=[102, 104])

    def test_empty_region(self):
        self.expect(7, 0, set(), [])

    def test_zero_block_is_valid_when_in_the_region(self):
        self.expect(0, 2, {0}, [0])


if __name__ == "__main__":
    unittest.main(argv=[sys.argv[0]], verbosity=2)
