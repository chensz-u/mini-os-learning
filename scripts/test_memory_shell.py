"""Run the three ordinary memory programs on a disposable normal Shell disk."""
import hashlib
import json
import subprocess
import sys
from build import NORMAL_FILE_PROGRAMS, ROOT, build
from test import boot
from memory_shell_acceptance import verify as verify_memory_shell


def main():
    build("shell")
    manifest = json.loads((ROOT / "build/fs-apps.manifest.json").read_text())
    assert manifest == list(NORMAL_FILE_PROGRAMS)
    symbols = subprocess.check_output(["riscv64-linux-gnu-nm", "-C", str(ROOT / "build/kernel.elf")], text=True)
    assert "frame_audit" not in symbols and "test_hooks" not in symbols and "test_control" not in symbols
    assert not any(s in symbols for s in ["test_reclaims", "RECLAIMS", "OpenFile::test_info"])
    assert not any(s in symbols for s in ["directory_probe", "allocation_failure"]), "directory test controls leaked into normal kernel"
    assert not {"directorycheck","directory_exec","directoryspace","directoryshutdown","directoryverify"} & set(manifest)
    assert "active_count" not in symbols and "cancel_test_owner" not in symbols
    assert not any(s in symbols for s in ['protection_probe','SWITCH_ENTRIES','register_start','register_probe'])
    assert not {'vmprotect','regcheck','reg_exec'} & set(manifest)
    image = ROOT / "build/test-memory-shell.img"
    subprocess.run([sys.executable, str(ROOT / "scripts/fs_image.py"), "--image", str(image),
                    "--apps", "build/fs-apps", "--force"], check=True)
    text = boot("memory-shell", {
        "required": ["[shell] user mode ready", "RESULT shell session-complete"],
        "timeout": 60
    }, image=image, stdin="cowdemo\nheapdemo\nvmstat\nshutdown\n")
    verify_memory_shell(text, manifest)
    from kernel_acceptance import verify as verify_kernel
    verify_kernel('T11',text)
    digest = lambda p: hashlib.sha256(p.read_bytes()).hexdigest()
    (ROOT / "build/memory-shell-verification.json").write_text(json.dumps({
        "programs": manifest, "kernel_sha256": digest(ROOT / "build/kernel.elf"),
        "image_sha256": digest(image), "log_sha256": digest(ROOT / "tests/logs/memory-shell.log"),
        "default_mode": "cow", "test_control_symbols": [], "exit": 0}, indent=2))
    print(f"normal memory Shell: three commands verified, {len(manifest)} exact normal apps, controls absent")


if __name__ == "__main__": main()
