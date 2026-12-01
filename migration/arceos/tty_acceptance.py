"""Check IRQ-driven serial input, task identity and exact byte delivery."""
from io_acceptance import one, ordered, reaped

BURST = bytes(ord('a') + i % 26 for i in range(1024))


def verify_tty(text):
    lines = text.splitlines()
    if any(marker in text for marker in ('USER PANIC', 'panicked at', 'Unhandled IRQ', 'Unhandled trap')):
        raise ValueError('unexpected interrupt or panic')
    root = one(lines, r'MINIOS ARCEOS process launch case=io-init pid=([1-9]\d*)')[1]
    both = one(lines, r'USER tty waiting both=([1-9]\d*)\+([1-9]\d*) send=A')
    first = one(lines, r'USER tty first=([1-9]\d*) value=65 remaining=([1-9]\d*) send=B')
    a, b = first.groups()
    if a == b or set(both.groups()) != {a, b}:
        raise ValueError('two distinct readers must receive one byte each')
    exit_a, wait_a = reaped(lines, root, a, 65)
    exit_b, wait_b = reaped(lines, root, b, 66)
    counts = one(lines, r'MINIOS ARCEOS console rx_irqs=([1-9]\d*)')
    finish = f'USER tty burst bytes=1024 checksum={sum(BURST)} pipe-eof=0'
    ordered(lines, both[0], exit_a, wait_a, first[0], exit_b, wait_b,
            f'USER tty second={b} value=66 closed=-9 send=pair',
            'USER tty pair=Z! retry=-14 empty=0 send=burst', finish,
            f'MINIOS ARCEOS process exit pid={root} status=0', counts[0],
            'MINIOS ARCEOS io-init stopped status=0')
    if int(counts[1]) < 2:
        raise ValueError('each blocked reader required a separate host input interrupt')
    return dict(readers=[int(a), int(b)], bytes=1028, rx_irqs=int(counts[1]))
