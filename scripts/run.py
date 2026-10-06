import pathlib
import subprocess
import sys
ROOT = pathlib.Path(__file__).resolve().parents[1]

def command(image=None):
    args = ["qemu-system-riscv64", "-machine", "virt", "-m", "128M", "-smp", "1", "-nographic",
            "-bios", str(ROOT / "bootloader/opensbi-riscv64.bin"), "-device",
            f"loader,file={ROOT / 'build/kernel.bin'},addr=0x80200000"]
    if image:
        args += ["-global", "virtio-mmio.force-legacy=true", "-drive", f"file={image},if=none,format=raw,id=disk0,cache=writethrough",
                 "-device", "virtio-blk-device,drive=disk0"]
    return args

if __name__ == "__main__":
    case=sys.argv[1] if len(sys.argv)>1 else "shell"
    if case in ["T15", "T16", "T18", "T19", "T20", "T21", "T22", "T29", "T30", "T31", "T32", "T33", "T34", "T35", "T36", "T37", "T38", "T39", "T40", "T41"]:
        raise SystemExit(f"{case} requires a disposable test disk: use make test CASE={case}")
    if case in ["shell","T11","T12","T13"] and not (ROOT/"build/fs.img").exists():
        subprocess.run([sys.executable,str(ROOT/"scripts/fs_image.py"),"--apps","build/fs-apps"],check=True)
    args = command(ROOT/"build/fs.img" if case in ["shell","T11","T12","T13"] else None)
    if "--debug" in sys.argv:
        args += ["-S", "-s"]
        print("Connect: gdb-multiarch build/kernel.elf -ex 'target remote :1234'", flush=True)
    subprocess.run(args, check=True)
