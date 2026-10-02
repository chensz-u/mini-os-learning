"""Regression tests for real subprocess readiness, evidence, and timeout handling."""
import pathlib
import sys
import tempfile
import unittest
from unittest.mock import patch
import test as runner

class HarnessTests(unittest.TestCase):
    def invoke(self, source, rules, stdin):
        with tempfile.TemporaryDirectory() as folder:
            root = pathlib.Path(folder)
            command = [sys.executable, "-u", "-c", source]
            with patch.object(runner, "ROOT", root), patch.object(runner, "command", return_value=command):
                try:
                    result = runner.boot("regression", rules, stdin=stdin)
                    error = None
                except AssertionError as exc:
                    result, error = None, str(exc)
                log = (root / "tests/logs/regression.log").read_text()
            return result, error, log

    def test_exit_before_readiness_keeps_log(self):
        result, error, log = self.invoke("print('BOOT FAILED')", {"required": []}, "help\n")
        self.assertIsNone(result)
        self.assertIn("before shell readiness", error)
        self.assertIn("BOOT FAILED", log)

    def test_readiness_then_input(self):
        source = "import sys; print('[shell] user mode ready'); print(sys.stdin.read())"
        result, error, log = self.invoke(source, {"required": ["help"], "timeout": 2}, "help\n")
        self.assertIsNone(error)
        self.assertEqual(result, log)
        self.assertIn("help", log)

    def test_timeout_keeps_partial_output(self):
        source = "import time; print('WAITING'); time.sleep(10)"
        result, error, log = self.invoke(source, {"required": [], "timeout": 0.2}, "help\n")
        self.assertIsNone(result)
        self.assertIn("timeout", error)
        self.assertIn("WAITING", log)

if __name__ == "__main__":
    unittest.main()
