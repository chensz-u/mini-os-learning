#!/usr/bin/env python3
"""Explicitly create an easy-fs image; normal runs keep the existing image."""
import argparse
from pathlib import Path
import subprocess
import sys


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--image", default="build/fs.img")
    parser.add_argument("--apps", default="build/fs-apps")
    parser.add_argument("--force", action="store_true", help="explicitly replace an existing regular image file")
    parser.add_argument("--test-fixtures", action="store_true", help="include malformed ELF and data fixtures")
    args = parser.parse_args()
    root = Path(__file__).resolve().parent.parent
    image = root / args.image
    if image.exists() and not args.force:
        print(f"fs-image: {image} exists; use --force explicitly to replace it", file=sys.stderr)
        return 1
    command = ["cargo", "run", "--locked", "-p", "fs-pack", "--release", "--", str(image), str(root / args.apps)]
    if args.force:
        command.append("--force")
    if args.test_fixtures:
        command.append("--test-fixtures")
    return subprocess.call(command, cwd=root)


if __name__ == "__main__":
    raise SystemExit(main())
