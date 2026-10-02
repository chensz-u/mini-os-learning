"""Verify unsafe update requests cannot invoke the image mutation process."""
import pathlib
import shutil
import subprocess
import sys
import tempfile
import unittest
import time

SCRIPT = pathlib.Path(__file__).with_name("fs_image.py")


class UpdateFrontDoorTests(unittest.TestCase):
    def invoke(self, image, *options):
        return subprocess.run([sys.executable, str(SCRIPT), "--image", str(image), "--update", *options],
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)

    def test_ambiguous_options_refused(self):
        result = self.invoke("unused.img", "--force")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("not allowed", result.stderr)

    @unittest.skipUnless(sys.platform.startswith("linux"), "Linux/WSL image locking")
    def test_busy_image_refused_and_bytes_preserved(self):
        with tempfile.TemporaryDirectory() as directory:
            image = pathlib.Path(directory) / "disk.img"
            image.write_bytes(b"do not touch")
            source = ("import fcntl,sys; f=open(sys.argv[1],'r+b'); "
                      "fcntl.lockf(f,fcntl.LOCK_EX); print('locked',flush=True); sys.stdin.read()")
            lock = subprocess.Popen([sys.executable, "-u", "-c", source, str(image)],
                                    stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
            try:
                self.assertEqual(lock.stdout.readline().strip(), "locked")
                result = self.invoke(image)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("cannot lock", result.stderr)
                self.assertEqual(image.read_bytes(), b"do not touch")
            finally:
                lock.communicate(input="", timeout=5)

    @unittest.skipUnless(sys.platform.startswith("linux") and shutil.which("qemu-system-riscv64"),
                         "Linux QEMU image-lock integration")
    def test_qemu_mounted_image_refused(self):
        import fcntl
        with tempfile.TemporaryDirectory() as directory:
            image = pathlib.Path(directory) / "disk.img"
            with image.open("wb") as backing:
                backing.truncate(32 * 1024 * 1024)
            guest = subprocess.Popen(["qemu-system-riscv64", "-machine", "virt", "-m", "32M",
                                      "-smp", "1", "-display", "none", "-serial", "none",
                                      "-monitor", "stdio", "-bios", "none", "-S", "-drive",
                                      f"file={image},format=raw,if=none,id=test", "-device",
                                      "virtio-blk-device,drive=test"], stdin=subprocess.PIPE,
                                     stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
            try:
                with image.open("r+b") as backing:
                    deadline = time.monotonic() + 5
                    while True:
                        try:
                            fcntl.lockf(backing, fcntl.LOCK_EX | fcntl.LOCK_NB)
                            fcntl.lockf(backing, fcntl.LOCK_UN)
                        except BlockingIOError:
                            break
                        self.assertIsNone(guest.poll(), "QEMU exited before locking its image")
                        self.assertLess(time.monotonic(), deadline, "QEMU did not lock its image")
                        time.sleep(0.02)
                result = self.invoke(image)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("cannot lock", result.stderr)
                self.assertEqual(image.read_bytes(), bytes(32 * 1024 * 1024))
            finally:
                try:
                    guest.communicate(input="quit\n", timeout=5)
                except subprocess.TimeoutExpired:
                    guest.kill()  # Only the paused QEMU created by this test.
                    guest.communicate()


if __name__ == "__main__":
    unittest.main()
