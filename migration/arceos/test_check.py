import unittest
import os
import subprocess
import sys
import tempfile
import hashlib
import io
import json
from pathlib import Path
from unittest.mock import patch
from check import ROOT, verify
import firmware
import check

LOG = """ArceOS boot output
MINIOS ARCEOS migration-v1 begin
MINIOS ARCEOS core argc=3 empty=preserved errno=-22 integer=min
MINIOS ARCEOS allocation bytes=4096 checksum=505160
MINIOS ARCEOS tasks first=21 second=34 sum=55
MINIOS ARCEOS migration-v1 complete
"""


class MigrationEvidence(unittest.TestCase):
    def test_build_mode_does_not_inherit_parent_test_features(self):
        for audit, eager, expected in [(False, False, ""), (True, False, "allocation-audit"),
                                      (False, True, "eager-fork"), (True, True, "allocation-audit,eager-fork")]:
            with tempfile.TemporaryDirectory() as temporary, patch.object(check, "ROOT", Path(temporary)), \
                    patch.dict(os.environ, {"MINIOS_ARCEOS_FEATURES": "kernel-trap-audit", "MINIOS_HEAP_ROUNDS": "999"}), \
                    patch.object(check.subprocess, "run", return_value=subprocess.CompletedProcess([], 2)) as build:
                with self.assertRaises(subprocess.CalledProcessError): check.main(audit,eager)
                self.assertEqual(build.call_args.kwargs["env"]["MINIOS_ARCEOS_FEATURES"], expected)
                self.assertEqual(build.call_args.kwargs["env"]["MINIOS_HEAP_ROUNDS"], "1")
                receipt=json.loads((Path(temporary)/'build/arceos/result.json').read_text())
                self.assertEqual(receipt['fork_mode'],'eager' if eager else 'cow')

    def test_heap_workload_bounds(self):
        for rounds in (0,8193):
            with self.assertRaises(ValueError): check.main(heap_rounds=rounds)

    def test_fork_mode_must_match_every_process_event(self):
        from test_userspace import userspace_log
        from test_allocation import allocation_log
        for mode in ('cow','eager'):
            verify(userspace_log(mode),0,False,mode)
            verify(allocation_log(mode),0,True,mode)
            with self.assertRaises(AssertionError): verify(userspace_log(mode),0,False,'eager' if mode=='cow' else 'cow')
        with self.assertRaises(AssertionError): verify(userspace_log(),0,False,'cow|eager')

    def test_build_failure_cannot_leave_previous_success_current(self):
        with tempfile.TemporaryDirectory(prefix="minios-arceos-result-") as temporary:
            root = Path(temporary)
            out = root / "build/arceos"
            out.mkdir(parents=True)
            (out / "result.json").write_text(json.dumps({"status": "passed", "elf_sha256": "old"}))
            (out / "serial.log").write_text("previous raw log\n")
            failure = subprocess.CompletedProcess(["bash", "migration/arceos/build.sh"], 2)
            with patch.object(check, "ROOT", root), patch.object(check.subprocess, "run", return_value=failure), \
                    patch.object(check.subprocess, "Popen") as qemu:
                with self.assertRaises(subprocess.CalledProcessError):
                    check.main()
                qemu.assert_not_called()
            current = json.loads((out / "result.json").read_text())
            self.assertEqual(current["status"], "build-failed")
            self.assertEqual(current["exit"], 2)
            self.assertFalse(current["qemu_started"])
            self.assertNotIn("elf_sha256", current)
            self.assertEqual((out / "serial.log").read_text(), "previous raw log\n")

    def test_bad_firmware_download_is_not_installed(self):
        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary) / "firmware.bin"
            with patch.object(firmware, "FIRMWARE", output), patch.object(
                    firmware.urllib.request, "urlopen", return_value=io.BytesIO(b"corrupted")):
                with self.assertRaisesRegex(ValueError, "archive hash mismatch"):
                    firmware.main()
            self.assertFalse(output.exists())

    def test_verified_firmware_is_reused_without_network(self):
        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary) / "firmware.bin"
            output.write_bytes(b"verified fixture")
            digest = hashlib.sha256(output.read_bytes()).hexdigest()
            with patch.object(firmware, "FIRMWARE", output), patch.object(
                    firmware, "FIRMWARE_SHA256", digest), patch.object(
                    firmware.urllib.request, "urlopen") as request:
                firmware.main()
                request.assert_not_called()

    @unittest.skipUnless(sys.platform.startswith("linux"), "build entry requires Linux/WSL")
    def test_unprepared_cache_does_not_bootstrap_during_build(self):
        with tempfile.TemporaryDirectory(prefix="minios-arceos-test-") as cache:
            result = subprocess.run(["bash", str(ROOT / "migration/arceos/build.sh")],
                                    env=dict(os.environ, MINIOS_ARCEOS_CACHE=cache),
                                    capture_output=True, text=True, timeout=15)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("Run bash migration/arceos/setup.sh", result.stderr)
            self.assertFalse(list(Path(cache).rglob("*.partial")))

    def test_valid(self):
        from test_userspace import userspace_log
        verify(userspace_log(), 0)

    def test_reject_false_success(self):
        rows = LOG.splitlines()
        invalid = ["\n".join(rows[:i] + rows[i + 1:]) for i in range(1, 6)]
        invalid += [LOG.replace("checksum=505160", "checksum=0"),
                    LOG.replace("first=21 second=34", "first=0 second=55"),
                    LOG + rows[3] + "\n", LOG + "panicked at worker\n",
                    "\n".join(rows[:2] + [rows[3], rows[2]] + rows[4:])]
        for text in invalid:
            with self.subTest(text=text), self.assertRaises(AssertionError):
                verify(text, 0)
        for exit_code in [1, -9]:
            with self.subTest(exit_code=exit_code), self.assertRaises(AssertionError):
                verify(LOG, exit_code)


if __name__ == "__main__":
    unittest.main()
