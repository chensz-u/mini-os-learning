import unittest

from heap_acceptance import verify_heap


def heap_rows(mode='cow', rounds=1):
    rows = [f'heap-model begin rounds={rounds} steps=512 pages=100 heap=2000']
    for index, (parent, child, seed, digest) in enumerate(
            [(8101, 8102, 1831565813, 94562), (8105, 8106, 3663131626, 84317)][:rounds], 1):
        rows.extend([f'heap-model round={index} seed={seed}',
                     f'process launch case=heap-model pid={parent}',
                     f'process fork parent={parent} child={child} mode={mode}',
                     f'process parked parent={parent} target={child}',
                     f'process exit pid={child} status={digest}',
                     f'process waited parent={parent} child={child} status={digest}',
                     f'process exit pid={parent} status=23',
                     f'process collected case=heap-model pid={parent} status=23 slots=0 blocked_observed=true',
                     f'heap-model recovered round={index} pages=100 heap=2000'])
    rows.append(f'heap-model complete rounds={rounds}')
    return ['MINIOS ARCEOS ' + line for line in rows]


class HeapModelAcceptance(unittest.TestCase):
    def test_two_seeds_and_recovered_resources(self):
        rows = heap_rows('eager', 2)
        verify_heap(rows, 2, 'eager', ('100', '2000'))
        log = '\n'.join(rows)
        for old, new in [('84317', '94562'), ('target=8106', 'target=8102'),
                         ('seed=3663131626', 'seed=1831565813'),
                         ('recovered round=2 pages=100', 'recovered round=2 pages=101')]:
            with self.subTest(field=old), self.assertRaises(AssertionError):
                verify_heap(log.replace(old, new).splitlines(), 2, 'eager', ('100', '2000'))
