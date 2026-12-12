"""Stop only the QEMU child created for a disposable persistence experiment."""
import json
import os
from pathlib import Path
import selectors
import socket
import subprocess
import tempfile
import time

from disk_device import inject
from shell import digest


def interrupt_write(command, image, sector, commands, serial, events, *, timeout=60):
    """Stop on a selected block request, then kill this paused VM without shutdown."""
    with tempfile.TemporaryDirectory(prefix='minios-stop-') as tmp:
        cfg = Path(tmp) / 'write.conf'
        command = list(command)
        index = command.index('-drive') + 1
        command[index] = command[index].replace(',cache=writethrough', '')
        rule = inject(command, cfg, 'write_aio', sector, once=True)
        # Use the launcher's synchronous host-cache policy, stopping on I/O error.
        command[index] = command[index].replace('cache=writeback,werror=report',
                                                'cache=writethrough,werror=stop')
        monitor, child = socket.socketpair()
        with monitor, child, serial.open('wb') as log, events.open('w') as trace:
            command.extend(['-S', '-chardev', f'socket,id=control,fd={child.fileno()}',
                            '-mon', 'chardev=control,mode=control'])
            report = dict(command=command, blkdebug=rule, sector=sector, inputs=commands,
                          before_sha256=digest(image))
            with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=subprocess.STDOUT, bufsize=0,
                                  pass_fds=(child.fileno(),)) as vm:
                child.close()
                try:
                    observe_stop(vm, monitor, log, trace, commands, timeout)
                finally:
                    if vm.poll() is None:
                        vm.kill()
                    report['qemu_exit'] = vm.wait(timeout=10)
        if report['qemu_exit'] != -9:
            raise AssertionError(f'VM exited before controlled interruption: {report}')
        report.update(after_sha256=digest(image), serial_sha256=digest(serial),
                      events_sha256=digest(events))
        return report


def observe_stop(vm, monitor, log, trace, commands, timeout):
    deadline = time.monotonic() + timeout
    pending = b''
    serial = bytearray()
    sent = 0
    failed = False
    ready = False
    with selectors.DefaultSelector() as selector:
        selector.register(monitor, selectors.EVENT_READ)
        selector.register(vm.stdout, selectors.EVENT_READ)
        while time.monotonic() < deadline:
            for key, _ in selector.select(max(0, deadline - time.monotonic())):
                data = os.read(key.fd, 65536)
                if not data:
                    raise RuntimeError(f'QEMU closed before STOP: {serial[-300:]!r}')
                if key.fileobj is vm.stdout:
                    log.write(data)
                    serial.extend(data)
                else:
                    pending += data
                    while b'\n' in pending:
                        line, pending = pending.split(b'\n', 1)
                        message = json.loads(line)
                        print(json.dumps(message), file=trace, flush=True)
                        if 'QMP' in message:
                            monitor.sendall(b'{"execute":"qmp_capabilities"}\n')
                        if 'error' in message:
                            raise RuntimeError(message)
                        if 'return' in message and not ready:
                            # Arm the monitor before any replay can start.
                            monitor.sendall(b'{"execute":"cont"}\n')
                            ready = True
                        if message.get('event') == 'BLOCK_IO_ERROR':
                            info = message['data']
                            if failed or info['operation'] != 'write' or info['action'] != 'stop':
                                raise AssertionError(message)
                            failed = True
                        if message.get('event') == 'STOP':
                            if not failed or sent != len(commands):
                                raise AssertionError('unexpected stop before requested write')
                            return
                if ready and sent < len(commands) and serial.count(b'mini-os> ') > sent:
                    vm.stdin.write(commands[sent].encode() + b'\n')
                    sent += 1
    raise TimeoutError(f'no block I/O stop after {sent} commands: {serial[-250:]!r}')
