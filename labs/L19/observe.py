"""Observe the real read-only checker on disposable, deliberately damaged images."""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import tempfile

BLOCK = 512
DATA_START = 1042
DATA_COUNT = 64494
BITMAP = 1026 * BLOCK


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def observe(executable):
    rows = []
    with tempfile.TemporaryDirectory(prefix="minios-L19-") as folder:
        root = Path(folder)
        apps = root / "apps"
        apps.mkdir()
        # Accepted packer fixture header, deliberately not a runnable application.
        (apps / "hello").write_bytes(b"\x7fELFownership-fixture")
        image = root / "clean.img"
        command = [str(executable), str(image), str(apps)]
        pack = subprocess.run(command, capture_output=True, text=True, timeout=30)
        if pack.returncode:
            raise RuntimeError(f"fixture creation failed: {pack.stdout}{pack.stderr}")
        original = image.read_bytes()
        if len(original) != 32 * 1024 * 1024:
            raise AssertionError("unexpected fixture image size")
        root_block = struct.unpack_from("<I", original, 2 * BLOCK + 4)[0]
        if not DATA_START <= root_block < DATA_START + DATA_COUNT:
            raise AssertionError("fixture root data block missing")
        # Find the first visible child from the actual directory, not a fixed inode ID.
        child = struct.unpack_from("<I", original, root_block * BLOCK + 28)[0]
        if not 0 < child < 4096:
            raise AssertionError("fixture child missing")
        free = next(i for i in range(DATA_COUNT)
                    if not original[BITMAP + i // 8] & (1 << (i % 8)))
        cases = [("clean", 0, "[fs-check] consistent:"),
                 ("unowned", 1, "has no owner"),
                 ("free-reference", 1, "references free block"),
                 ("duplicate", 1, "duplicate block")]
        for name, expected_exit, marker in cases:
            data = bytearray(original)
            if name == "unowned":
                data[BITMAP + free // 8] |= 1 << (free % 8)
            elif name == "free-reference":
                bit = root_block - DATA_START
                data[BITMAP + bit // 8] &= ~(1 << (bit % 8))
            elif name == "duplicate":
                struct.pack_into("<I", data, 2 * BLOCK + child * 128 + 4, root_block)
            target = root / (name + ".img")
            target.write_bytes(data)
            before = digest(target)
            command = [str(executable), str(target), "--check"]
            result = subprocess.run(command, capture_output=True, text=True, timeout=30)
            row = {"case": name, "command": command, "exit": result.returncode,
                   "stdout": result.stdout, "stderr": result.stderr,
                   "sha256_before": before, "sha256_after": digest(target)}
            rows.append(row)
            if (result.returncode != expected_exit or marker not in result.stdout + result.stderr
                    or row["sha256_after"] != before):
                raise AssertionError(json.dumps(rows, indent=2))
    return rows


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fs-pack", required=True, type=Path)
    args = parser.parse_args()
    tool = args.fs_pack.resolve(strict=True)
    print(json.dumps({"tool_sha256": digest(tool), "cases": observe(tool)}, indent=2))
