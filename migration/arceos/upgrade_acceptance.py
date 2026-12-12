"""Check output from the v0.4.1 Shell and byte streams with no trailing newline."""
import re

from shell_session import verify


def historical(text, commands, results, stopped):
    if any(word in text for word in ('USER PANIC', 'KERNEL PANIC', 'panicked at')):
        raise ValueError('historical Shell panicked')
    parts = text.split('mini-os> ')
    if len(parts) != len(commands) + 1 or '[shell] user mode ready' not in parts[0]:
        raise ValueError('historical Shell startup or command count')
    for cmd, section in zip(commands, parts[1:]):
        if cmd == 'shutdown':
            if section.splitlines().count(stopped) != 1:
                raise ValueError('missing clean shutdown')
        else:
            result, status = results[cmd]
            lines = section.splitlines()
            exit_line = f'[shell] child exit={status}'
            if lines.count(result) != 1 or lines.count(exit_line) != 1 or lines.index(result) >= lines.index(exit_line):
                raise ValueError(f'{cmd}: expected output followed by child exit {status}')


def current(text, commands, outputs, raw_files):
    # cat writes exactly the stored bytes. For a file with no LF the kernel's
    # child exit immediately follows those bytes on the same physical line.
    parts = text.split('mini-os> ')
    if len(parts) != len(commands) + 1:
        raise ValueError('upgraded Shell prompt count')
    for idx, cmd in enumerate(commands, 1):
        if cmd not in raw_files:
            continue
        section = parts[idx]
        stages = re.findall(r'^\[shell\] stage=0 child=([1-9]\d*) exit=0$', section, re.M)
        if len(stages) != 1:
            raise ValueError(f'{cmd}: missing child identity')
        data = raw_files[cmd]
        end = f'MINIOS ARCEOS process exit pid={stages[0]} status=0'
        boundary = f'\n{data}{end}\n'
        if section.count(boundary) != 1:
            raise ValueError(f'{cmd}: retained file content or child exit changed')
        parts[idx] = section.replace(boundary, f'\n{data}\n{end}\n')
    verify('mini-os> '.join(parts), commands, outputs)
