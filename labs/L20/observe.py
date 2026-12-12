"""Compare a student's plan with an existing QEMU run. No image access."""
import hashlib
import json
from pathlib import Path
import runpy
import sys


def observe(plan, report):
    data = json.loads(report.read_text(encoding='utf-8'))
    runs = {r['name']: r for r in data['runs']}
    if data['status'] != 'passed' or len(runs) != len(data['runs']):
        raise ValueError('need a complete run with unique stages')
    if 'diagnostics' not in data or 'retry-new' not in runs:
        raise ValueError('run make arceos-recovery with the L20 version of the runner')
    diagnostics = {(d['sha256'], d['reason']) for d in data['diagnostics']}

    def serial(name):
        raw = (report.parent / f'journal-{name}.log').read_bytes()
        if hashlib.sha256(raw).hexdigest() != runs[name]['serial_sha256']:
            raise ValueError(f'{name}: serial file belongs to another run')
        return raw.decode(errors='replace').splitlines()

    def compare(stop, restart, *, readonly=False, damaged=False):
        src, dst = runs[stop], runs[restart]
        serial(stop)
        lines = serial(restart)
        same_disk = src['after_sha256'] == dst['before_sha256']
        if damaged and same_disk:
            raise ValueError(f'{restart}: expected a distinct, damaged copy')
        if not damaged and not same_disk:
            raise ValueError(f'{restart}: wrong disk history')
        # redo maps home sector to log slot. The single corrupted copy
        # changes one payload byte, leaving the destination list intact.
        redo = src['redo']
        targets = [int(k) for k in sorted(redo, key=redo.get)]
        count = len(targets) or None
        if count is not None:
            reason = ('corrupt journal' if damaged else
                      f'journal needs recovery: committed sectors={count}')
            if (dst['before_sha256'], reason) not in diagnostics:
                raise ValueError(f'{restart}: missing offline diagnosis')
        result = plan(count, targets.copy(), not damaged, readonly)
        if 'rejected_errno' in dst:
            expected = dst['rejected_errno']
            event = f'MINIOS ARCEOS boot failed stage=mount errno={expected}'
        else:
            replayed = dst['replayed']
            if replayed != len(targets):
                raise ValueError(f'{restart}: guest did not replay the expected count')
            expected = targets + ['flush', 'clear', 'flush'] if targets else []
            event = f'MINIOS ARCEOS journal v=1 replayed={replayed}'
        if result != expected or lines.count(event) != 1:
            raise ValueError(f'{stop} -> {restart}: got {result!r}, expected {expected!r} and {event}')
        print(f'{stop} -> {restart}: {result}')

    compare('precommit', 'old', readonly=True)
    compare('checkpoint', 'dirty-ro', readonly=True)
    compare('checkpoint', 'bad-payload', damaged=True)
    compare('replay', 'new')
    compare('orphan', 'reclaim')
    compare('error-marker', 'retry-old')
    compare('error-install', 'retry-new')


if __name__ == '__main__':
    if len(sys.argv) != 3:
        sys.exit('usage: python3 labs/L20/observe.py SOLUTION.py JOURNAL-RESULT.json')
    observe(runpy.run_path(sys.argv[1])['plan'], Path(sys.argv[2]))
