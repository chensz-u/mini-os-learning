import pathlib
import subprocess
import sys
ROOT = pathlib.Path(__file__).resolve().parents[1]

def command(image=None):
    args = ["qemu-system-riscv64", "-machine", "virt", "-m", "128M", "-smp", "1", "-nographic",
            "-bios", str(ROOT / "bootloader/opensbi-riscv64.bin"), "-device",
            f"loader,file={ROOT / 'build/kernel.bin'},addr=0x80200000"]
    if image:
        args += ["-global", "virtio-mmio.force-legacy=true", "-drive", f"file={image},if=none,format=raw,id=disk0",
                 "-device", "virtio-blk-device,drive=disk0"]
    return args

if __name__ == "__main__":
    args = command()
    if "--debug" in sys.argv:
        args += ["-S", "-s"]
        print("Connect: gdb-multiarch build/kernel.elf -ex 'target remote :1234'", flush=True)
    subprocess.run(args, check=True)
