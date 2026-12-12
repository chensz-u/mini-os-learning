"""Ordered COW ownership, rollback and retry evidence."""
import re


def verify_cow(rows, audit, fork_mode="cow"):
    position = 0
    identities = set()
    def take(pattern):
        nonlocal position
        if position >= len(rows): raise AssertionError('missing COW event')
        match = re.fullmatch('MINIOS ARCEOS ' + pattern, rows[position])
        if not match: raise AssertionError(f'COW event {position}: {rows[position]}')
        position += 1
        return match
    def identity(value):
        pid = int(value)
        if pid in identities: raise AssertionError('COW task identity reused')
        identities.add(pid)
        return pid
    def rollback(operation, pid, kind, nth):
        values = take(rf'cow user-rollback operation={operation} pid={pid} kind={kind} nth={nth} attempts={nth} triggered=true window=cleared error=-12 mappings=unchanged references=unchanged bytes=unchanged before_pages=([0-9]+) after_pages=([0-9]+) before_heap=([0-9]+) after_heap=([0-9]+)')
        if values[1] != values[2] or values[3] != values[4]: raise AssertionError('user COW rollback leaked')
    def user(case, injection=None):
        parent = identity(take(rf'process launch case={case} pid=([1-9][0-9]*)')[1])
        child = identity(take(rf'process fork parent={parent} child=([1-9][0-9]*) mode={fork_mode}')[1])
        two = case in ('cow-copyout','cow-wait-oom','cow-after-failure')
        if two:
            sibling = identity(take(rf'process fork parent={parent} child=([1-9][0-9]*) mode={fork_mode}')[1])
        take(rf'process parked parent={parent} target={child}')
        status = 37
        if case in ('heap-shrink', 'heap-bounds', 'heap-execute', 'heap-fault-oom'):
            access, address, status = {
                'heap-shrink': ('read', '0x500000', -11), 'heap-bounds': ('read','0x501000',-11),
                'heap-execute': ('execute','0x500000',-11), 'heap-fault-oom': ('write','0x500000',-12),
            }[case]
            if case == 'heap-fault-oom':
                take(rf'heap user-rollback op=fault pid={child} kind=2 nth=2 triggered=true active_root=same bytes=zero pages=[0-9]+ heap=[0-9]+')
            take(rf'user fault pid={child} access={access} address={address} status={status}')
        elif case == 'cow-readonly':
            status = -11
            take(rf'user fault pid={child} access=write address=0x10000 status=-11')
        elif case == 'cow-fault-oom':
            status = -12
            kind,nth = injection
            rollback('fault',child,kind,nth)
            take(rf'user fault pid={child} access=write address=0x12000 status=-12')
        take(rf'process exit pid={child} status={status}')
        if case == 'heap-wait-oom':
            take(rf'heap user-rollback op=wait pid={parent} kind=2 nth=3 triggered=true active_root=same bytes=zero pages=[0-9]+ heap=[0-9]+')
            take(rf'process wait-failed parent={parent} child={child} error=-12 zombie=preserved')
        if case == 'cow-wait-oom':
            kind,nth = injection
            rollback('wait',parent,kind,nth)
            take(rf'process wait-failed parent={parent} child={child} error=-12 zombie=preserved')
        take(rf'process waited parent={parent} child={child} status={status}')
        if case == 'heap-wait-oom':
            take(rf'heap user-rollback op=vmstat pid={parent} kind=2 nth=3 triggered=true active_root=same bytes=zero pages=[0-9]+ heap=[0-9]+')
            take(rf'heap vmstat-retry pid={parent} version=1 brk=0x501000 heap_resident=4 process_lazy=4')
        if two:
            take(rf'process parked parent={parent} target={sibling}')
            take(rf'process exit pid={sibling} status=41')
            take(rf'process waited parent={parent} child={sibling} status=41')
        take(rf'process exit pid={parent} status=23')
        take(rf'process collected case={case} pid={parent} status=23 slots=0 blocked_observed=true')
    take('cow-v1 begin')
    baseline = take(r'cow baseline pages=([0-9]+) heap=([0-9]+)').groups()
    for number in range(1, 9):
        take(rf'cow round={number} begin')
        usage = take(r'cow compared data_pages=3 eager_extra_pages=6 cow_extra_pages=3 eager_extra_heap=([1-9][0-9]*) cow_extra_heap=([1-9][0-9]*) shared=3')
        if int(usage[1]) <= int(usage[2]): raise AssertionError('incorrect shared ownership accounting')
        take('cow rejected-range readonly-tail=EFAULT overflow=EFAULT mappings=unchanged references=unchanged bytes=00,00 resources=unchanged')
        take('cow split pages=2 parent=ghijkl child=UVWXYZ readonly=EFAULT exclusive_copies=0')
        for case in ('cow-copyout','cow-readonly'):
            user(case)
            result = 'parent_stack=100 first_stack=0 sibling_stack=99 status=37,41 bytes=isolated' if case == 'cow-copyout' else 'status=-11 readonly=preserved'
            if take(rf'cow user case={case} {result} pages=([0-9]+) heap=([0-9]+)').groups() != baseline:
                raise AssertionError('COW user case leaked')
        if take(rf'cow round={number} complete pages=([0-9]+) heap=([0-9]+)').groups() != baseline:
            raise AssertionError('COW cycle leaked resources')
    parent = identity(take(r'process launch case=rust-cow-loop pid=([1-9][0-9]*)')[1])
    for _ in range(64):
        child = identity(take(rf'process fork parent={parent} child=([1-9][0-9]*) mode={fork_mode}')[1])
        take(rf'process parked parent={parent} target={child}')
        take(rf'process exit pid={child} status=37')
        take(rf'process waited parent={parent} child={child} status=37')
    take(rf'process exit pid={parent} status=23')
    take(rf'process collected case=rust-cow-loop pid={parent} status=23 slots=0 blocked_observed=true')
    if take(r'cow rust iterations=64 child=37 parent=23 data=isolated stack=preserved slots=0 pages=([0-9]+) heap=([0-9]+)').groups() != baseline:
        raise AssertionError('Rust COW loop leaked resources')
    for case in ('heap-shrink','heap-execute','heap-bounds'):
        user(case)
    take('heap vmstat reserved=64 resident=64 data=64 tables=3 allocator_delta=67')
    take('heap regrow data=1 tables=3 process_lazy=65 root=same')
    for pages in (8, 256):
        eager = take(rf'cow measure mode=eager data_pages={pages} copied_pages={pages} extra_pages={pages+3} extra_heap=([1-9][0-9]*) elapsed_ns=([0-9]+) scope=memory-only')
        clone_heap = None
        for writes in (0, 1, pages):
            values = take(rf'cow measure mode=cow data_pages={pages} written_pages={writes} copied_pages={writes} clone_extra_pages=3 written_extra_pages={writes+3} clone_extra_heap=([1-9][0-9]*) written_extra_heap=([1-9][0-9]*) clone_ns=([0-9]+) prepare_write_ns=([0-9]+) scope=memory-only')
            cloned, written = int(values[1]), int(values[2])
            if clone_heap is not None and cloned != clone_heap:
                raise AssertionError('COW measurement clone baseline changed')
            clone_heap = cloned
            if (writes == 0 and written != cloned) or (writes > 0 and written <= cloned):
                raise AssertionError('COW measurement ownership accounting mismatch')
            if int(eager[1]) <= cloned:
                raise AssertionError('eager measurement omitted ownership allocation')
        if take(rf'cow measure data_pages={pages} complete pages=([0-9]+) heap=([0-9]+)').groups() != baseline:
            raise AssertionError('COW measurement leaked resources')
    if audit:
        pressure = take(r'heap pressure held_pages=([1-9][0-9]*) free_before=4 free_after=4 error=-12 retry=abcdef pages=([0-9]+) heap=([0-9]+)')
        if pressure.groups()[1:] != baseline:
            raise AssertionError('physical pressure test did not recover resources')
        for op in ('map', 'fork', 'protect', 'unmap'):
            if take(rf'mmap rollback op={op} kind=2 nth=1 triggered=true error=-12 unchanged=true retry=ok pages=([0-9]+) heap=([0-9]+)').groups() != baseline:
                raise AssertionError('mapping metadata rollback leaked')
        for kind, count in ((1, 6), (2, 3)):
            take(rf'mmap profile kind={kind} attempts={count}')
            for nth in range(1, count+1):
                if take(rf'mmap rollback op=cross kind={kind} nth={nth} triggered=true error=-12 root=same refs=same retry=mapped parent=old pages=([0-9]+) heap=([0-9]+)').groups() != baseline:
                    raise AssertionError('mapping transaction leaked')
        # The pinned allocator reports physical page attempts separately from
        # metadata. Every measured attempt has its own rollback and retry.
        for op, kind, count in (
            ('reserve', 2, 3), ('inherit', 1, 3), ('inherit', 2, 2),
            ('cross', 1, 6), ('cross', 2, 3), ('neighbor', 1, 1), ('neighbor', 2, 2),
        ):
            take(rf'mmap shared-profile op={op} kind={kind} attempts={count}')
            for nth in range(1, count + 1):
                result = take(rf'mmap shared-rollback op={op} kind={kind} nth={nth} triggered=true '
                              r'error=-12 root=same pins=same retry=ok pages=([0-9]+) heap=([0-9]+)')
                if result.groups() != baseline:
                    raise AssertionError('shared anonymous rollback leaked')
        for kind, count in ((1, 1), (2, 2)):
            for nth in range(1,count+1):
                if take(rf'heap neighbor kind={kind} nth={nth} triggered=true error=-12 root=same retry=x pages=([0-9]+) heap=([0-9]+)').groups() != baseline:
                    raise AssertionError('neighbor fault rollback leaked')
        for shape in ('lazy-lazy', 'shared-lazy'):
            for kind, count in ((1, 7), (2, 3)):
                take(rf'heap profile range={shape} kind={kind} attempts={count}')
                for nth in range(1,count+1):
                    if take(rf'heap rollback range={shape} kind={kind} nth={nth} error=-12 triggered=true root=same bytes=unchanged retry=abcdef pages=([0-9]+) heap=([0-9]+)').groups() != baseline:
                        raise AssertionError('heap transaction leaked')
        user('heap-fault-oom')
        user('heap-wait-oom')
        for operation, kind, count in [('clone',1,3), ('clone',2,1), ('write',1,2), ('write',2,3)]:
            for nth in range(1,count+1):
                resources = take(rf'cow rollback operation={operation} kind={kind} nth={nth} attempts={nth} triggered=true window=cleared error=-12 mappings=unchanged references=unchanged parent=abcdef child=abcdef before_pages=([0-9]+) after_pages=([0-9]+) before_heap=([0-9]+) after_heap=([0-9]+)')
                if resources[1] != resources[2] or resources[3] != resources[4]:
                    raise AssertionError('COW rollback leaked resources')
                if take(rf'cow retry operation={operation} kind={kind} nth={nth} result=ok pages=([0-9]+) heap=([0-9]+)').groups() != baseline:
                    raise AssertionError('COW retry leaked resources')
        if fork_mode == 'cow':
            for operation,kind,count in [('wait',1,2),('wait',2,3),('fault',1,1),('fault',2,2)]:
                for nth in range(1,count+1):
                    take(rf'cow user-injection operation={operation} kind={kind} nth={nth} begin')
                    user('cow-'+operation+'-oom',(kind,nth))
                    user('cow-after-failure')
                    if take(rf'cow user-injection operation={operation} kind={kind} nth={nth} complete pages=([0-9]+) heap=([0-9]+)').groups() != baseline:
                        raise AssertionError('COW fault recovery leaked')
    take('cow-v1 complete')
    if position != len(rows): raise AssertionError('extra COW event')
    return baseline
