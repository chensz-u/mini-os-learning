import unittest
from cow_acceptance import verify_cow


def cow_rows(audit=False, mode='cow'):
    rows = ['MINIOS ARCEOS cow-v1 begin', 'MINIOS ARCEOS cow baseline pages=100 heap=2000']
    next_pid = 2000
    def user(case, injection=None):
        nonlocal next_pid
        parent, child, sibling = next_pid,next_pid+1,next_pid+2
        next_pid += 3
        rows.extend([f'MINIOS ARCEOS process launch case={case} pid={parent}',
                     f'MINIOS ARCEOS process fork parent={parent} child={child} mode={mode}'])
        two = case in ('cow-copyout','cow-wait-oom','cow-after-failure')
        if two: rows.append(f'MINIOS ARCEOS process fork parent={parent} child={sibling} mode={mode}')
        rows.append(f'MINIOS ARCEOS process parked parent={parent} target={child}')
        error = -11 if case == 'cow-readonly' else (-12 if case == 'cow-fault-oom' else 37)
        def rollback(operation, pid):
            kind,nth = injection
            rows.append(f'MINIOS ARCEOS cow user-rollback operation={operation} pid={pid} kind={kind} nth={nth} attempts={nth} triggered=true window=cleared error=-12 mappings=unchanged references=unchanged bytes=unchanged before_pages=109 after_pages=109 before_heap=2400 after_heap=2400')
        if case == 'cow-fault-oom': rollback('fault',child)
        if error < 0:
            address = '0x10000' if error == -11 else '0x12000'
            rows.append(f'MINIOS ARCEOS user fault pid={child} access=write address={address} status={error}')
        rows.append(f'MINIOS ARCEOS process exit pid={child} status={error}')
        if case == 'cow-wait-oom':
            rollback('wait',parent)
            rows.append(f'MINIOS ARCEOS process wait-failed parent={parent} child={child} error=-12 zombie=preserved')
        rows.append(f'MINIOS ARCEOS process waited parent={parent} child={child} status={error}')
        if two:
            rows.extend([f'MINIOS ARCEOS process parked parent={parent} target={sibling}',
                         f'MINIOS ARCEOS process exit pid={sibling} status=41',
                         f'MINIOS ARCEOS process waited parent={parent} child={sibling} status=41'])
        rows.extend([f'MINIOS ARCEOS process exit pid={parent} status=23',
                     f'MINIOS ARCEOS process collected case={case} pid={parent} status=23 slots=0 blocked_observed=true'])
    for number in range(1, 9):
        rows += [f'MINIOS ARCEOS cow round={number} begin',
                 'MINIOS ARCEOS cow compared data_pages=3 eager_extra_pages=6 cow_extra_pages=3 eager_extra_heap=144 cow_extra_heap=72 shared=3',
                 'MINIOS ARCEOS cow rejected-range readonly-tail=EFAULT overflow=EFAULT mappings=unchanged references=unchanged bytes=00,00 resources=unchanged',
                 'MINIOS ARCEOS cow split pages=2 parent=ghijkl child=UVWXYZ readonly=EFAULT exclusive_copies=0']
        for case in ['cow-copyout','cow-readonly']:
            user(case)
            result = 'parent_stack=100 first_stack=0 sibling_stack=99 status=37,41 bytes=isolated' if case == 'cow-copyout' else 'status=-11 readonly=preserved'
            rows.append(f'MINIOS ARCEOS cow user case={case} {result} pages=100 heap=2000')
        rows.append(f'MINIOS ARCEOS cow round={number} complete pages=100 heap=2000')
    parent = next_pid
    rows.append(f'MINIOS ARCEOS process launch case=rust-cow-loop pid={parent}')
    for number in range(1,65):
        child = parent + number
        rows += [f'MINIOS ARCEOS process fork parent={parent} child={child} mode={mode}',
                 f'MINIOS ARCEOS process parked parent={parent} target={child}',
                 f'MINIOS ARCEOS process exit pid={child} status=37',
                 f'MINIOS ARCEOS process waited parent={parent} child={child} status=37']
    next_pid += 65
    rows += [f'MINIOS ARCEOS process exit pid={parent} status=23',
             f'MINIOS ARCEOS process collected case=rust-cow-loop pid={parent} status=23 slots=0 blocked_observed=true',
             'MINIOS ARCEOS cow rust iterations=64 child=37 parent=23 data=isolated stack=preserved slots=0 pages=100 heap=2000']
    def heap_case(case, cause=None, oom_wait=False):
        nonlocal next_pid
        parent, child = next_pid, next_pid+1
        next_pid += 2
        status = cause[2] if cause else 37
        rows.extend([f'MINIOS ARCEOS process launch case={case} pid={parent}',
                     f'MINIOS ARCEOS process fork parent={parent} child={child} mode={mode}',
                     f'MINIOS ARCEOS process parked parent={parent} target={child}'])
        if status == -12:
            rows.append(f'MINIOS ARCEOS heap user-rollback op=fault pid={child} kind=2 nth=2 triggered=true active_root=same bytes=zero pages=109 heap=2400')
        if cause:
            rows.append(f'MINIOS ARCEOS user fault pid={child} access={cause[0]} address={cause[1]} status={status}')
        rows.append(f'MINIOS ARCEOS process exit pid={child} status={status}')
        if oom_wait:
            rows.extend([f'MINIOS ARCEOS heap user-rollback op=wait pid={parent} kind=2 nth=3 triggered=true active_root=same bytes=zero pages=109 heap=2400',
                         f'MINIOS ARCEOS process wait-failed parent={parent} child={child} error=-12 zombie=preserved'])
        rows.append(f'MINIOS ARCEOS process waited parent={parent} child={child} status={status}')
        if oom_wait:
            rows.extend([f'MINIOS ARCEOS heap user-rollback op=vmstat pid={parent} kind=2 nth=3 triggered=true active_root=same bytes=zero pages=109 heap=2400',
                         f'MINIOS ARCEOS heap vmstat-retry pid={parent} version=1 brk=0x501000 heap_resident=4 process_lazy=4'])
        rows.extend([f'MINIOS ARCEOS process exit pid={parent} status=23',
                     f'MINIOS ARCEOS process collected case={case} pid={parent} status=23 slots=0 blocked_observed=true'])
    heap_case('heap-shrink', ('read','0x500000',-11))
    heap_case('heap-execute', ('execute','0x500000',-11))
    heap_case('heap-bounds', ('read','0x501000',-11))
    rows += ['MINIOS ARCEOS heap vmstat reserved=64 resident=64 data=64 tables=3 allocator_delta=67',
             'MINIOS ARCEOS heap regrow data=1 tables=3 process_lazy=65 root=same']
    for pages in (8, 256):
        rows.append(f'MINIOS ARCEOS cow measure mode=eager data_pages={pages} copied_pages={pages} extra_pages={pages+3} extra_heap={48*pages} elapsed_ns=100 scope=memory-only')
        for writes in (0, 1, pages):
            rows.append(f'MINIOS ARCEOS cow measure mode=cow data_pages={pages} written_pages={writes} copied_pages={writes} clone_extra_pages=3 written_extra_pages={3+writes} clone_extra_heap={24*pages} written_extra_heap={24*(pages+writes)} clone_ns=200 prepare_write_ns=300 scope=memory-only')
        rows.append(f'MINIOS ARCEOS cow measure data_pages={pages} complete pages=100 heap=2000')
    if audit:
        rows.append('MINIOS ARCEOS heap pressure held_pages=98 free_before=4 free_after=4 error=-12 retry=abcdef pages=100 heap=2000')
        for op in ('map', 'fork', 'protect', 'unmap'):
            rows.append(f'MINIOS ARCEOS mmap rollback op={op} kind=2 nth=1 triggered=true error=-12 unchanged=true retry=ok pages=100 heap=2000')
        for kind, count in ((1, 6), (2, 3)):
            rows.append(f'MINIOS ARCEOS mmap profile kind={kind} attempts={count}')
            for nth in range(1, count+1):
                rows.append(f'MINIOS ARCEOS mmap rollback op=cross kind={kind} nth={nth} triggered=true error=-12 root=same refs=same retry=mapped parent=old pages=100 heap=2000')
        for operation, allocations in [('reserve', (0, 3)), ('inherit', (3, 2)),
                                       ('cross', (6, 3)), ('neighbor', (1, 2))]:
            for kind, count in enumerate(allocations, 1):
                if count:
                    rows.append(f'MINIOS ARCEOS mmap shared-profile op={operation} kind={kind} attempts={count}')
                for nth in range(1, count + 1):
                    rows.append(f'MINIOS ARCEOS mmap shared-rollback op={operation} kind={kind} nth={nth} triggered=true error=-12 root=same pins=same retry=ok pages=100 heap=2000')
        for kind,nth in ((1,1),(2,1),(2,2)):
            rows.append(f'MINIOS ARCEOS heap neighbor kind={kind} nth={nth} triggered=true error=-12 root=same retry=x pages=100 heap=2000')
        for shape in ('lazy-lazy','shared-lazy'):
            for kind,count in ((1,7),(2,3)):
                rows.append(f'MINIOS ARCEOS heap profile range={shape} kind={kind} attempts={count}')
                for nth in range(1,count+1):
                    rows.append(f'MINIOS ARCEOS heap rollback range={shape} kind={kind} nth={nth} error=-12 triggered=true root=same bytes=unchanged retry=abcdef pages=100 heap=2000')
        heap_case('heap-fault-oom',('write','0x500000',-12))
        heap_case('heap-wait-oom',oom_wait=True)
        for op, kind, count in [('clone', 1, 3), ('clone', 2, 1), ('write', 1, 2), ('write', 2, 3)]:
            for nth in range(1, count + 1):
                rows += [f'MINIOS ARCEOS cow rollback operation={op} kind={kind} nth={nth} attempts={nth} triggered=true window=cleared error=-12 mappings=unchanged references=unchanged parent=abcdef child=abcdef before_pages=109 after_pages=109 before_heap=2400 after_heap=2400',
                         f'MINIOS ARCEOS cow retry operation={op} kind={kind} nth={nth} result=ok pages=100 heap=2000']
        if mode == 'cow':
            for operation,kind,count in [('wait',1,2),('wait',2,3),('fault',1,1),('fault',2,2)]:
                for nth in range(1,count+1):
                    rows.append(f'MINIOS ARCEOS cow user-injection operation={operation} kind={kind} nth={nth} begin')
                    user('cow-'+operation+'-oom',(kind,nth))
                    user('cow-after-failure')
                    rows.append(f'MINIOS ARCEOS cow user-injection operation={operation} kind={kind} nth={nth} complete pages=100 heap=2000')
    return rows + ['MINIOS ARCEOS cow-v1 complete']


class CowEvidence(unittest.TestCase):
    def test_mapping_rollback_requires_real_failure_and_retry(self):
        rows = cow_rows(True)
        for key in ('op=unmap', 'op=protect', 'op=cross kind=1 nth=6', 'op=cross kind=2 nth=3'):
            i = next(i for i,row in enumerate(rows) if key in row)
            for change in ([], [rows[i].replace('triggered=true', 'triggered=false')],
                           [rows[i].replace('retry=', 'missing=')], [rows[i].replace('heap=2000', 'heap=2001')]):
                with self.subTest(key=key), self.assertRaises(AssertionError):
                    verify_cow(rows[:i] + change + rows[i+1:], True)

    def test_anonymous_shared_allocation_rollback(self):
        rows = cow_rows(True)
        for key in ('shared-profile op=cross kind=1', 'shared-rollback op=reserve kind=2 nth=3',
                    'shared-rollback op=inherit kind=1 nth=3', 'shared-rollback op=cross kind=2 nth=3',
                    'shared-rollback op=neighbor kind=2 nth=2'):
            pos = next(i for i, row in enumerate(rows) if key in row)
            entry = rows[pos]
            variants = [[], [entry, entry], [rows[pos-1]]]
            if 'profile' in key:
                variants.append([entry.replace('attempts=6', 'attempts=5')])
            else:
                variants.extend([[entry.replace(a, b)] for a, b in [
                    ('triggered=true', 'triggered=false'), ('pages=100', 'pages=101'),
                    ('pins=same', 'pins=changed'), ('heap=2000', 'heap=1999'), ('retry=ok', 'retry=fail')]])
            for change in variants:
                with self.subTest(key=key, change=change), self.assertRaises(AssertionError):
                    verify_cow(rows[:pos] + change + rows[pos+1:], True)

    def test_heap_failed_transaction_evidence(self):
        rows = cow_rows(True)
        at = next(i for i,row in enumerate(rows) if 'range=shared-lazy kind=1 nth=7 ' in row)
        for replacement in ([], [rows[at-1]], [rows[at].replace('retry=abcdef','retry=none')],
                            [rows[at].replace('pages=100','pages=101')]):
            with self.assertRaises(AssertionError):
                verify_cow(rows[:at] + replacement + rows[at+1:], True)

    def test_vmstat_requires_physical_counts_and_real_retry(self):
        original = '\n'.join(cow_rows(True))
        for old, new in [('tables=3 allocator_delta=67', 'tables=4 allocator_delta=67'),
                         ('heap_resident=4 process_lazy=4', 'heap_resident=4 process_lazy=2'),
                         ('op=vmstat', 'op=wait'), ('free_after=4', 'free_after=3'),
                         ('held_pages=98', 'held_pages=0')]:
            self.assertIn(old, original)
            with self.subTest(field=old), self.assertRaises(AssertionError):
                verify_cow(original.replace(old, new, 1).splitlines(), True)

    def test_measurements_require_copy_counts_and_recovery_not_speedup(self):
        rows = cow_rows()
        verify_cow(rows, False)
        text = '\n'.join(rows)
        for old, new in [('copied_pages=256', 'copied_pages=255'),
                         ('written_pages=1 copied_pages=1', 'written_pages=1 copied_pages=0'),
                         ('written_extra_pages=4', 'written_extra_pages=3'),
                         ('written_extra_heap=192', 'written_extra_heap=193'),
                         ('data_pages=256 complete pages=100', 'data_pages=256 complete pages=101')]:
            self.assertIn(old, text)
            with self.subTest(change=old), self.assertRaises(AssertionError):
                verify_cow(text.replace(old,new,1).splitlines(), False)

    def test_normal_and_audit(self):
        for audit in (False, True):
            for mode in ('cow','eager'): verify_cow(cow_rows(audit,mode), audit,mode)

    def test_reject_missing_reordered_and_cross_round_events(self):
        rows = cow_rows()
        bad = [rows[:i] + rows[i+1:] for i in range(len(rows))]
        bad += [rows[:i] + [rows[i]] + rows[i:] for i in range(2, 6)]
        bad += [rows[:3] + rows[4:7] + [rows[3]] + rows[7:]]
        for sample in bad:
            with self.subTest(sample=sample), self.assertRaises(AssertionError): verify_cow(sample, False)

    def test_reject_wrong_resources_permissions_and_trigger(self):
        text = '\n'.join(cow_rows(True))
        changes = [('cow_extra_pages=3','cow_extra_pages=6'), ('shared=3','shared=0'),
                   ('exclusive_copies=0','exclusive_copies=1'), ('readonly=EFAULT','readonly=ok'),
                   ('parent=ghijkl','parent=UVWXYZ'), ('triggered=true','triggered=false'),
                   ('window=cleared','window=armed'), ('attempts=2','attempts=1'),
                   ('mappings=unchanged','mappings=changed'), ('references=unchanged','references=changed'),
                   ('after_pages=109','after_pages=110'), ('after_heap=2400','after_heap=2401'),
                   ('result=ok pages=100','result=ok pages=101'), ('complete pages=100','complete pages=101')]
        changes += [('first_stack=0','first_stack=100'), ('sibling_stack=99','sibling_stack=100'),
                    ('readonly-tail=EFAULT','readonly-tail=ok'), ('overflow=EFAULT','overflow=ok'),
                    ('bytes=00,00','bytes=58,00'), ('resources=unchanged','resources=changed')]
        for old, new in changes:
            self.assertIn(old, text)
            with self.subTest(change=(old,new)), self.assertRaises(AssertionError):
                verify_cow(text.replace(old,new,1).splitlines(), True)

    def test_reject_missing_or_duplicate_retry(self):
        rows = cow_rows(True)
        index = next(i for i,row in enumerate(rows) if 'cow retry' in row)
        for sample in [rows[:index]+rows[index+1:], rows[:index]+[rows[index]]+rows[index:]]:
            with self.assertRaises(AssertionError): verify_cow(sample, True)

    def test_user_failure_and_recovery_are_associated(self):
        rows = cow_rows(True)
        index = next(i for i,row in enumerate(rows) if 'cow user-rollback operation=wait' in row)
        mutations = [rows[:index]+rows[index+1:], rows[:index]+[rows[index]]+rows[index:],
                     rows[:index-1]+[rows[index],rows[index-1]]+rows[index+1:]]
        text = '\n'.join(rows)
        for old,new in [('zombie=preserved','zombie=consumed'),('status=-12','status=-11'),
                        ('bytes=unchanged','bytes=changed'),('mode=cow','mode=eager'),
                        ('operation=wait pid=','operation=fault pid=')]:
            mutations.append(text.replace(old,new,1).splitlines())
        for sample in mutations:
            with self.subTest(sample=sample[index]), self.assertRaises(AssertionError): verify_cow(sample,True)

    def test_rust_iterations_cannot_be_omitted_or_duplicated(self):
        rows=cow_rows()
        begin=next(i for i,row in enumerate(rows) if 'launch case=rust-cow-loop' in row)
        for sample in [rows[:begin+1]+rows[begin+5:], rows[:begin+1]+rows[begin+1:begin+5]+rows[begin+1:]]:
            with self.assertRaises(AssertionError): verify_cow(sample,False)
        text='\n'.join(rows)
        for old,new in [('iterations=64','iterations=63'),('data=isolated','data=shared'),('stack=preserved','stack=changed')]:
            with self.assertRaises(AssertionError): verify_cow(text.replace(old,new,1).splitlines(),False)
