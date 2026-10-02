#!/usr/bin/env python3
"""Explicitly create an easy-fs image; normal runs keep the existing image."""
import argparse
import os
from pathlib import Path
import subprocess
import sys


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--image", default="build/fs.img")
    parser.add_argument("--apps", default="build/fs-apps")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--force", action="store_true", help="explicitly replace an existing regular image file")
    mode.add_argument("--update", action="store_true", help="update apps in an offline image, preserving unrelated files")
    parser.add_argument("--test-fixtures", action="store_true", help="include malformed ELF and data fixtures")
    args = parser.parse_args()
    if args.update and args.test_fixtures:
        parser.error("--update cannot be combined with --test-fixtures")
    root = Path(__file__).resolve().parent.parent
    image = root / args.image
    if image.exists() and not (args.force or args.update):
        print(f"fs-image: {image} exists; use --force explicitly to replace it", file=sys.stderr)
        return 1
    command = ["cargo", "run", "--locked", "-p", "fs-pack", "--release", "--", str(image), str(root / args.apps)]
    if args.force:
        command.append("--force")
    if args.test_fixtures:
        command.append("--test-fixtures")
    if args.update:
        command.append("--update")
        try:
            import fcntl
            # POSIX byte-range locks also conflict with QEMU's Linux OFD locks.
            # Hold the original inode lock until the child finishes replacing it.
            flags = os.O_RDWR | os.O_NOFOLLOW | os.O_CLOEXEC
            with os.fdopen(os.open(image, flags), "r+b") as backing:
                fcntl.lockf(backing, fcntl.LOCK_EX | fcntl.LOCK_NB)
                return subprocess.call(command, cwd=root)
        except ImportError:
            print("fs-update: run in Linux/WSL", file=sys.stderr)
            return 1
        except OSError as error:
            print(f"fs-update: cannot lock image; shut down its QEMU first: {error}", file=sys.stderr)
            return 1
    return subprocess.call(command, cwd=root)


if __name__ == "__main__":
    raise SystemExit(main())
