"""Apply the reviewed patch only to the pinned, matching ArceOS source files."""
import hashlib
import json
from pathlib import Path
import subprocess


def digest(path):
    return hashlib.sha256(path.read_bytes().replace(b"\r\n", b"\n")).hexdigest() if path.exists() else None


def apply_overlay(root, patch, manifest):
    states = []
    for name, hashes in manifest.items():
        current = digest(root / name)
        if current == hashes["patched"]:
            states.append("patched")
        elif current == hashes["base"]:
            states.append("base")
        else:
            raise RuntimeError(f"ArceOS overlay would overwrite a different edit: {name}")
    if all(state == "patched" for state in states):
        return
    if not all(state == "base" for state in states):
        raise RuntimeError("partly applied ArceOS overlay; preserve files and inspect the diff")
    subprocess.run(["git", "apply", "--check", str(patch)], cwd=root, check=True)
    subprocess.run(["git", "apply", str(patch)], cwd=root, check=True)
    if any(digest(root / name) != hashes["patched"] for name, hashes in manifest.items()):
        raise RuntimeError("ArceOS overlay output does not match its source manifest")


def main():
    here = Path(__file__).resolve().parent
    upstream = here.parents[1] / "third_party/arceos"
    manifest = json.loads((here / "patches/arceos.json").read_text())
    head = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=upstream, text=True).strip()
    if head != manifest["revision"]:
        raise RuntimeError("ArceOS overlay revision mismatch")
    changed = subprocess.check_output(["git", "diff", "--name-only", "HEAD"], cwd=upstream, text=True).splitlines()
    changed += subprocess.check_output(["git", "ls-files", "--others", "--exclude-standard"], cwd=upstream, text=True).splitlines()
    if set(changed) - set(manifest["files"]):
        raise RuntimeError("additional ArceOS edits are outside the recorded overlay; preserve and review them")
    apply_overlay(upstream, here / "patches/arceos.patch", manifest["files"])


if __name__ == "__main__":
    main()
