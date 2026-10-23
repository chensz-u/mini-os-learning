"""Generated-output preservation checks against real temporary files."""
import json
import pathlib
import tempfile
import unittest
from unittest.mock import patch
import build as builder

from build import copy_generated, prune_apps, NORMAL_FILE_PROGRAMS


class BuildOutputTests(unittest.TestCase):
    def test_build_record_binds_artifacts_and_passed_compile_environment(self):
        with patch.object(builder, "BUILD", self.root):
            (self.root / "kernel.elf").write_bytes(b"ELF")
            (self.root / "kernel.bin").write_bytes(b"loader")
            builder.record_build("T16", {"FORK_MODE": "eager", "MINI_OS_ROUNDS": "17"})
            record = json.loads((self.root / "kernel.build.json").read_text())
            self.assertEqual(record["case"], "T16")
            self.assertEqual(record["config"]["fork_mode"], "eager")
            self.assertEqual(record["config"]["mini_os_rounds"], "17")
            self.assertEqual(record["config"]["mini_os_fd_rounds"], "8")
            self.assertEqual(record["kernel_sha256"], builder.hashlib.sha256(b"ELF").hexdigest())
            self.assertEqual(record["binary_sha256"], builder.hashlib.sha256(b"loader").hexdigest())

    def test_build_record_rejects_symlink_before_writing(self):
        outside = self.root / "outside"
        outside.write_bytes(b"preserve")
        (self.root / "kernel.build.json").symlink_to(outside)
        with patch.object(builder, "BUILD", self.root), self.assertRaises(ValueError):
            builder.record_build("shell", {"FORK_MODE": "cow"})
        self.assertEqual(outside.read_bytes(), b"preserve")

    def test_normal_manifest_contains_only_29_supported_apps(self):
        self.assertEqual(len(NORMAL_FILE_PROGRAMS), 29)
        self.assertEqual(NORMAL_FILE_PROGRAMS[-5:], ("rm", "df", "mkdir", "rmdir", "pwd"))
        self.assertTrue(set(NORMAL_FILE_PROGRAMS).isdisjoint({"unlinkcheck", "unlink_exec", "unlinkspace", "unlinkshutdown", "unlinkverify", "directorycheck", "directory_exec", "directoryspace", "directoryshutdown", "directoryverify"}))

    def test_fs_pack_host_tests_serialize_shared_block_cache_use(self):
        makefile = pathlib.Path(__file__).resolve().parents[1] / "Makefile"
        commands = [line.strip() for line in makefile.read_text().splitlines()
                    if line.strip().startswith("cargo test")]
        self.assertIn("cargo test --locked -p fs-pack -- --test-threads=1", commands)
        self.assertFalse(any("-p mini-abi -p learning-core -p fs-pack" in line
                             for line in commands))

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = pathlib.Path(self.temp.name)
        self.apps = self.root / "apps"
        self.apps.mkdir()
        self.manifest = self.root / "apps.manifest.json"

    def test_missing_manifest_preserves_unrecorded_known_program(self):
        hello = self.apps / "hello"
        hello.write_bytes(b"user-owned")
        prune_apps(self.apps, ["peer"], self.manifest)
        self.assertEqual(hello.read_bytes(), b"user-owned")
        self.assertEqual(json.loads(self.manifest.read_text()), ["peer"])

    def test_invalid_manifest_never_grants_deletion_rights(self):
        for value in ["not-json", '{}', '"hello"', '[3]', '["hello",3]',
                      '["hello","../outside"]', '["hello",""]',
                      '["hello",".."]', '["hello","."]',
                      '["hello","a\\\\b"]', '["hello","a\\u0000b"]']:
            with self.subTest(value=value):
                hello = self.apps / "hello"
                hello.write_bytes(b"preserve")
                self.manifest.write_text(value)
                prune_apps(self.apps, ["peer"], self.manifest)
                self.assertEqual(hello.read_bytes(), b"preserve")

    def test_only_valid_recorded_stale_regular_files_are_pruned(self):
        for name in ["stale", "hello", "current"]:
            (self.apps / name).write_bytes(name.encode())
        (self.apps / "directory").mkdir()
        outside = self.root / "outside"
        outside.write_bytes(b"outside")
        (self.apps / "link").symlink_to(outside)
        self.manifest.write_text(json.dumps(["stale", "current", "directory", "link"]))
        prune_apps(self.apps, ["current"], self.manifest)
        self.assertFalse((self.apps / "stale").exists())
        self.assertEqual((self.apps / "hello").read_bytes(), b"hello")
        self.assertEqual((self.apps / "current").read_bytes(), b"current")
        self.assertTrue((self.apps / "directory").is_dir())
        self.assertTrue((self.apps / "link").is_symlink())
        self.assertEqual(outside.read_bytes(), b"outside")

    def test_symlink_copy_target_is_rejected_without_modifying_its_target(self):
        source = self.root / "source"
        outside = self.root / "outside"
        source.write_bytes(b"new-program")
        outside.write_bytes(b"user-owned")
        target = self.apps / "hello"
        target.symlink_to(outside)
        with self.assertRaises(ValueError):
            copy_generated(source, target)
        self.assertEqual(outside.read_bytes(), b"user-owned")
        self.assertTrue(target.is_symlink())
        linked_dir = self.root / "linked-dir"
        linked_dir.symlink_to(self.apps, target_is_directory=True)
        with self.assertRaises(ValueError):
            copy_generated(source, linked_dir / "new-file")
        self.assertFalse((self.apps / "new-file").exists())

    def test_symlink_manifest_is_rejected_without_modifying_target(self):
        outside = self.root / "outside"
        outside.write_bytes(b'["hello"]')
        self.manifest.symlink_to(outside)
        (self.apps / "hello").write_bytes(b"preserve")
        with self.assertRaises(ValueError):
            prune_apps(self.apps, ["peer"], self.manifest)
        self.assertEqual(outside.read_bytes(), b'["hello"]')
        self.assertEqual((self.apps / "hello").read_bytes(), b"preserve")


if __name__ == "__main__":
    unittest.main()
