"""Boot a historical disk, update its apps offline, and verify retained data."""
import hashlib
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from build import build
import run
from test import boot

ROOT = Path(__file__).resolve().parents[1]


def invoke(*args, cwd=ROOT, env=None):
    subprocess.run(args, cwd=cwd, env=env, check=True)


def session(checkout, image, name, commands, required):
    previous = run.ROOT
    run.ROOT = checkout
    try:
        text=boot(name, {"required": required,
                           "forbidden": ["KERNEL PANIC", "[fault]"],
                           "timeout": 20}, image=image, stdin=commands)
        if checkout==ROOT:
            from kernel_acceptance import verify
            verify('T11',text)
        return text
    finally:
        run.ROOT = previous


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    # A normal build only prepares executables, never the user's persistent disk.
    build("shell")
    with tempfile.TemporaryDirectory(prefix="minios-upgrade-") as folder:
        folder = Path(folder)
        old = folder / "v03"
        image = folder / "upgrade.img"
        # Different source snapshots must not overwrite each other's Cargo binaries.
        historical_env = dict(os.environ, CARGO_TARGET_DIR=str(folder / "old-target"))
        invoke("git", "clone", "--quiet", "--no-hardlinks", "--no-checkout",
               str(ROOT), str(old))
        invoke("git", "checkout", "--quiet", "--detach", "v0.3.0", cwd=old)
        invoke(sys.executable, "scripts/build.py", "shell", cwd=old, env=historical_env)
        invoke(sys.executable, "scripts/fs_image.py", "--image", str(image),
               "--apps", "build/fs-apps", cwd=old, env=historical_env)
        session(old, image, "upgrade-old",
                "writefile upgrade.txt retained-v03-data\nwritefile note.txt keep-my-note\n"
                "cat upgrade.txt\nshutdown\n",
                ["[cat] retained-v03-data\n[task] cat exit=0", "RESULT shell session-complete"])
        before = digest(image)
        session(ROOT, image, "upgrade-before",
                "ls\ncat upgrade.txt\nshutdown\n",
                ["[shell] exec failed=-2", "[cat] retained-v03-data\n[task] cat exit=0"])
        if digest(image) != before:
            raise AssertionError("new kernel changed the old disk during read-only use")
        # All sessions have exited: use the same locking wrapper as make fs-update.
        invoke(sys.executable, "scripts/fs_image.py", "--image", str(image),
               "--apps", "build/fs-apps", "--update")
        session(ROOT, image, "upgrade-after",
                'ls\nps\nfree\ncat upgrade.txt\nwritefile quoted.txt "中文 空格"\n'
                "cat quoted.txt\ncat note.txt\nfscheck\nhistory\nshutdown\n",
                ["\nls ", "PID PPID STATE NAME", "heap total=",
                 "retained-v03-data[task] cat exit=0", "中文 空格[task] cat exit=0", "keep-my-note[task] cat exit=0",
                 "USER zero-read badfd=-9",
                 '\n1 ls\n2 ps\n3 free\n4 cat upgrade.txt\n'
                 '5 writefile quoted.txt "中文 空格"\n6 cat quoted.txt\n'
                 '7 cat note.txt\n8 fscheck\n'])
        updated = digest(image)
        # The new wait wrapper must fall back to 260 on the historical kernel.
        # Its embedded old shell execs the NEW disk lifecycle/exec_child ELF.
        session(old, image, "upgrade-new-app-old-kernel",
                "lifecycle\ncat upgrade.txt\nshutdown\n",
                ["USER parent status=23 rounds=6", "retained-v03-data[task] cat exit=0",
                 "RESULT shell session-complete"])
        if digest(image) != updated:
            raise AssertionError("new-app/old-kernel compatibility changed user data")
        session(ROOT, image, "upgrade-restart",
                "cat upgrade.txt\ncat quoted.txt\ncat note.txt\nshutdown\n",
                ["retained-v03-data[task] cat exit=0", "中文 空格[task] cat exit=0", "keep-my-note[task] cat exit=0"])
        if digest(image) != updated:
            raise AssertionError("read-only restart changed the upgraded disk")
        session(ROOT, image, "upgrade-empty-note",
                "writefile note.txt ''\nfscheck\nshutdown\n",
                ["[writefile] note.txt bytes=0", "USER zero-read badfd=-9"])
        # Directory trees are new-kernel state. Do not boot the historical kernel
        # again after this point: old-kernel/new-tree compatibility is unsupported.
        session(ROOT, image, "upgrade-tree-create",
                "mkdir upgrade-tree\nmkdir upgrade-tree/sub\n"
                "writefile upgrade-tree/sub/kept preserved-tree-data\n"
                "cd upgrade-tree/sub\npwd\ncd ..\npwd\ncd\nshutdown\n",
                ["mkdir: created upgrade-tree", "mkdir: created upgrade-tree/sub",
                 "/upgrade-tree/sub\n", "/upgrade-tree\n"])
        invoke(sys.executable, "scripts/fs_image.py", "--image", str(image),
               "--apps", "build/fs-apps", "--update")
        tree_updated = digest(image)
        session(ROOT, image, "upgrade-tree-restart",
                "cd upgrade-tree/sub\npwd\ncat kept\ncd ..\npwd\nls .\ncd\n"
                "cat upgrade.txt\ncat quoted.txt\nshutdown\n",
                ["/upgrade-tree/sub\n", "/upgrade-tree\n", "\nsub/ 0\n",
                 "preserved-tree-data[task] cat exit=0",
                 "retained-v03-data[task] cat exit=0", "中文 空格[task] cat exit=0"])
        if digest(image) != tree_updated:
            raise AssertionError("read-only updated tree restart changed disk")
    print("upgrade: v0.3 data and new tree retained, new apps/quotes/history verified, restart unchanged")


if __name__ == "__main__":
    main()
