"""Observe the current fatal external-I/O boundary on a disposable read-only disk."""
import pathlib
import subprocess
import sys
import tempfile

from build import build
import test as runner

ROOT = pathlib.Path(__file__).resolve().parents[1]


def main():
    build("shell")
    with tempfile.TemporaryDirectory(prefix="minios-readonly-") as folder:
        image = pathlib.Path(folder) / "readonly.img"
        subprocess.run([sys.executable, str(ROOT / "scripts/fs_image.py"),
                        "--image", str(image), "--apps", "build/fs-apps"], check=True)
        original = runner.command

        def readonly(path):
            args = original(path)
            args[args.index("-drive") + 1] += ",readonly=on"
            return args

        try:
            runner.command = readonly
            runner.boot("io-readonly", {
                "required": ["KERNEL PANIC", "VirtIO block write"],
                "forbidden": ["RESULT shell session-complete", "[fault]"],
                "timeout": 15,
            }, image, "writefile io-error.txt provoke-write\nshutdown\n")
        finally:
            runner.command = original
    print("io-readonly: expected fatal device write error observed; recovery NOT implemented")


if __name__ == "__main__":
    main()
