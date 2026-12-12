import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from overlay import apply_overlay


class OverlayTests(unittest.TestCase):
    def test_recorded_patch_replays_on_pinned_source(self):
        here = Path(__file__).resolve().parent
        upstream = here.parents[1] / "third_party/arceos"
        manifest = json.loads((here / "patches/arceos.json").read_text())
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            subprocess.run(["git", "init", "-q", str(root)], check=True)
            for name, hashes in manifest["files"].items():
                if hashes["base"] is not None:
                    data = subprocess.check_output(["git", "show", manifest["revision"] + ":" + name], cwd=upstream)
                    path = root / name
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.write_bytes(data)
            apply_overlay(root, here / "patches/arceos.patch", manifest["files"])
            apply_overlay(root, here / "patches/arceos.patch", manifest["files"])

    def test_apply_idempotence_and_preserve_other_edits(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            subprocess.run(["git", "init", "-q", str(root)], check=True)
            patch = root / "change.patch"
            patch.write_text("diff --git a/input.txt b/input.txt\n--- a/input.txt\n+++ b/input.txt\n@@ -1 +1 @@\n-old\n+new\n")
            file = root / "input.txt"
            file.write_bytes(b"old\n")
            manifest = {"input.txt": {"base": hashlib.sha256(b"old\n").hexdigest(),
                                       "patched": hashlib.sha256(b"new\n").hexdigest()}}
            apply_overlay(root, patch, manifest)
            self.assertEqual(file.read_bytes(), b"new\n")
            apply_overlay(root, patch, manifest)
            file.write_bytes(b"other edit\n")
            with self.assertRaises(RuntimeError): apply_overlay(root, patch, manifest)
            self.assertEqual(file.read_bytes(), b"other edit\n")
