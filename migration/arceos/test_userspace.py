"""Protocol examples written from the user-program contract, not the verifier."""
import unittest
import shutil
import struct
import subprocess
import tempfile
import os
import sys
from pathlib import Path
from check import verify
from test_check import LOG as FOUNDATION


def successful(case, pid):
    return [
        f"MINIOS ARCEOS user launch case={case} pid={pid} arg={pid:#x}",
        f"MINIOS ARCEOS user syscall pid={pid} nr=172 result={pid}",
        f"MINIOS ARCEOS user syscall pid={pid} nr=172 result={pid}",
        f"MINIOS ARCEOS user syscall pid={pid} nr=9999 result=-38",
        f"MINIOS ARCEOS user exit pid={pid} status=23",
        f"MINIOS ARCEOS user collected case={case} pid={pid} status=23 calls=3 faults=0",
    ]


def faulted(case, pid, access, address):
    argument = address if case == "kernel-read" else pid
    return [
        f"MINIOS ARCEOS user launch case={case} pid={pid} arg={argument:#x}",
        f"MINIOS ARCEOS user fault pid={pid} access={access} address={address:#x} status=-11",
        f"MINIOS ARCEOS user collected case={case} pid={pid} status=-11 calls=0 faults=1",
    ]


def trapped(case, pid):
    cause, status = (3, -5) if case.startswith("break") else (2, -4)
    return [f"MINIOS ARCEOS user launch case={case} pid={pid} arg={pid:#x}",
            f"MINIOS ARCEOS user trap pid={pid} cause={cause} pc=0x10004 value=0x0 status={status}",
            f"MINIOS ARCEOS user collected case={case} pid={pid} status={status} calls=0 faults=1"]


def userspace_log(mode="cow"):
    rows = FOUNDATION.splitlines()[:-1]
    rows += ["MINIOS ARCEOS uspace-v1 begin"] + successful("warmup", 7)
    rows += ["MINIOS ARCEOS user preemption pid=7 request=1 response=2"]
    rows += ["MINIOS ARCEOS user baseline pages=88 heap=1234"]
    rows += ["MINIOS ARCEOS user rejected case=truncated error=InvalidInput pages=88 heap=1234",
             "MINIOS ARCEOS user rejected case=entry-data error=InvalidInput pages=88 heap=1234"]
    for round_number in range(1, 9):
        rows += [f"MINIOS ARCEOS user round={round_number} begin"]
        for case, pid, access, address in [("ok", 8, None, 0), ("null-read", 9, "read", 0),
                ("text-write", 10, "write", 0x10000), ("stack-execute", 11, "execute", 0x7ffff0),
                ("kernel-read", 12, "read", 0xffffffc080201234), ("preempt", 13, None, 0),
                ("rust", 15, None, 0), ("illegal", 16, None, 0), ("break32", 17, None, 0),
                ("break16", 18, None, 0), ("privileged", 19, None, 0), ("ok-after", 20, None, 0)]:
            pid += (round_number - 1) * 20
            rows += trapped(case, pid) if case in ("illegal", "break32", "break16", "privileged") else (successful(case, pid) if access is None else faulted(case, pid, access, address))
            if case == "preempt":
                rows += [f"MINIOS ARCEOS user preemption pid={pid} request=1 response=2"]
            rows += [f"MINIOS ARCEOS user resources case={case} pages=88 heap=1234"]
        rows += [f"MINIOS ARCEOS user round={round_number} complete"]
    from test_process import process_rows
    from test_exec import exec_rows
    from test_cow import cow_rows
    from test_heap import heap_rows
    rows += ["MINIOS ARCEOS uspace-v1 complete"] + process_rows(mode=mode) + exec_rows(mode=mode) + cow_rows(mode=mode) + heap_rows(mode) + ["MINIOS ARCEOS migration-v1 complete"]
    return "\n".join(rows) + "\n"


class UserspaceEvidence(unittest.TestCase):
    def test_reject_false_exception_isolation(self):
        good = userspace_log()
        for bad in [good.replace("cause=2 ", "cause=20 "),
                    good.replace("status=-4", "status=0"),
                    good.replace("pc=0x10004", "pc=0xffffffc080000000"),
                    "\n".join(row for row in good.splitlines() if "user trap" not in row),
                    good.replace("user trap pid=16", "user trap pid=17")]:
            with self.subTest(log=bad[:80]), self.assertRaises(AssertionError):
                verify(bad, 0)

    @unittest.skipUnless(sys.platform.startswith("linux"), "requires the isolated WSL toolchain")
    def test_rust_linker_change_rebuilds_user_image(self):
        here = Path(__file__).resolve().parent
        root = here.parents[1]
        with tempfile.TemporaryDirectory(prefix="minios-rust-user-") as directory:
            temporary = Path(directory)
            probe = temporary / "migration/arceos/rust-user"
            shutil.copytree(here / "rust-user", probe)
            shutil.copytree(root / "abi", temporary / "abi")
            linker = probe / "linker.ld"
            command = ["bash", str(here / "env.sh"), "cargo", "build", "--locked", "--offline",
                       "--manifest-path", str(probe / "Cargo.toml"), "--target", "riscv64gc-unknown-none-elf",
                       "--target-dir", str(temporary / "target"), "--release"]
            env = dict(os.environ, RUSTFLAGS=f"-C link-arg=-T{linker} -C link-arg=--no-relax")
            first = subprocess.run(command, env=env, capture_output=True, text=True, timeout=60)
            self.assertEqual(first.returncode, 0, first.stderr)
            linker.write_text("not a linker script\n")
            second = subprocess.run(command, env=env, capture_output=True, text=True, timeout=60)
            self.assertNotEqual(second.returncode, 0,
                                "changed linker script was ignored; cached ELF reported success\n" + second.stderr)

    @unittest.skipUnless(shutil.which("riscv64-linux-gnu-as") and shutil.which("riscv64-linux-gnu-ld"),
                         "requires existing RISC-V binutils")
    def test_user_elf_has_real_zero_fill_tail(self):
        users = Path(__file__).resolve().parent / "users"
        with tempfile.TemporaryDirectory(prefix="minios-user-elf-") as directory:
            output = Path(directory)
            subprocess.run(["riscv64-linux-gnu-as", "-march=rv64imac", "-mabi=lp64",
                            "--defsym", "MODE=0", "--defsym", "SYS_GETPID=172",
                            "--defsym", "SYS_EXIT=93", "--defsym", "ERR_NOSYS=-38",
                            str(users / "probe.S"), "-o", str(output / "probe.o")], check=True)
            subprocess.run(["riscv64-linux-gnu-ld", "--no-relax", "-T", str(users / "linker.ld"),
                            str(output / "probe.o"), "-o", str(output / "probe.elf")], check=True)
            image = (output / "probe.elf").read_bytes()
        offset = struct.unpack_from("<Q", image, 32)[0]
        size, count = struct.unpack_from("<HH", image, 54)
        loads = [struct.unpack_from("<IIQQQQQQ", image, offset + index * size)
                 for index in range(count)]
        loads = [header for header in loads if header[0] == 1]
        self.assertEqual([header[1] for header in loads], [5, 4, 6])
        writable = loads[-1]
        self.assertGreaterEqual(writable[6] - writable[5], 16,
                                "BSS probe must exercise bytes absent from the ELF file")

    def test_old_foundation_is_not_userspace_success(self):
        with self.assertRaises(AssertionError):
            verify(FOUNDATION, 0)

    def test_valid(self):
        verify(userspace_log(), 0)

    def test_reject_incomplete_or_false_userspace(self):
        good = userspace_log()
        rows = good.splitlines()
        invalid = ["\n".join(rows[:i] + rows[i + 1:])
                   for i, line in enumerate(rows) if "user " in line or "uspace-v1" in line]
        invalid += [good.replace("pid=8 nr=172 result=8", "pid=8 nr=172 result=9", 1),
                    good.replace("case=ok pages=88", "case=ok pages=89"),
                    good.replace("case=ok pages=88 heap=1234", "case=ok pages=88 heap=1235"),
                    good.replace("pages=88 heap=1234", "pages=88 heap=1235", 2),
                    good.replace("case=text-write pid=10 status=-11", "case=text-write pid=10 status=0"),
                    good.replace("pid=9 access=read", "pid=9 access=write"),
                    good.replace("pid=13", "pid=8").replace("nr=172 result=13", "nr=172 result=8"),
                    good.replace("nr=9999 result=-38", "nr=9999 result=0"),
                    good.replace("user exit pid=8 status=23", "user exit pid=8 status=1"),
                    good.replace("user syscall pid=8 nr=9999 result=-38",
                                 "user syscall pid=8 nr=9999 result=-38\n"
                                 "MINIOS ARCEOS user syscall pid=8 nr=9999 result=-38"),
                    good.replace("user fault pid=9", "user fault pid=10"),
                    good.replace("address=0x10000", "address=0x0"),
                    good.replace("arg=0xffffffc080201234", "arg=0x1234"),
                    good.replace("address=0xffffffc080201234", "address=0xffffffc080201238"),
                    good.replace("request=1 response=2", "request=0 response=2"),
                    good.replace("request=1 response=2", "request=1 response=0"),
                    good + "kernel panic\n"]
        # Move a real syscall out of its owning task's interval without changing counts.
        event = "MINIOS ARCEOS user syscall pid=8 nr=9999 result=-38\n"
        invalid += [event + good.replace(event, "")]
        # Preserve all events, but move a first-round result into the second round.
        invalid += [good.replace(event, "").replace("MINIOS ARCEOS user round=2 begin\n",
                    "MINIOS ARCEOS user round=2 begin\n" + event)]
        for index, text in enumerate(invalid):
            with self.subTest(index=index), self.assertRaises(AssertionError):
                verify(text, 0)


if __name__ == "__main__":
    unittest.main()
