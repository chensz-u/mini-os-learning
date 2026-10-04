"""Run the three ordinary memory programs on a disposable normal Shell disk."""
import hashlib
import json
import subprocess
import sys
from build import ROOT, build
from test import boot


def main():
    build("shell")
    manifest = json.loads((ROOT / "build/fs-apps.manifest.json").read_text())
    assert len(manifest) == 22 and {"cowdemo", "heapdemo", "vmstat"} <= set(manifest)
    assert not any(name.startswith(("vmcheck", "vmfail", "vmcombo", "vmbench", "vm_exec", "fd_", "rollback_")) for name in manifest)
    symbols = subprocess.check_output(["riscv64-linux-gnu-nm", str(ROOT / "build/kernel.elf")], text=True)
    assert "frame_audit" not in symbols and "test_hooks" not in symbols
    assert not any(s in symbols for s in ['protection_probe','SWITCH_ENTRIES','register_start','register_probe'])
    assert not {'vmprotect','regcheck','reg_exec'} & set(manifest)
    image = ROOT / "build/test-memory-shell.img"
    subprocess.run([sys.executable, str(ROOT / "scripts/fs_image.py"), "--image", str(image),
                    "--apps", "build/fs-apps", "--force"], check=True)
    text = boot("memory-shell", {
        "required": ["USER cowdemo isolation=both-directions exit=31 released=3",
                     "USER heapdemo lazy=4 zero=4 isolated=1 shrink=4 regrow-zero=4 bounds=4",
                     "vmstat v1:", "mode=0", "fork_bytes=0", "RESULT shell session-complete"],
        "counts": {"[shell] child exit=0": 3},
        "forbidden": ["USER PANIC", "KERNEL PANIC", "[fault]", "[vmfault]"], "timeout": 60
    }, image=image, stdin="cowdemo\nheapdemo\nvmstat\nshutdown\n")
    from kernel_acceptance import verify
    verify('T11',text)
    digest = lambda p: hashlib.sha256(p.read_bytes()).hexdigest()
    (ROOT / "build/memory-shell-verification.json").write_text(json.dumps({
        "programs": manifest, "kernel_sha256": digest(ROOT / "build/kernel.elf"),
        "image_sha256": digest(image), "log_sha256": digest(ROOT / "tests/logs/memory-shell.log"),
        "default_mode": "cow", "test_control_symbols": [], "exit": 0}, indent=2))
    print("normal memory Shell: three programs verified, 22 normal apps, controls absent")


if __name__ == "__main__": main()
