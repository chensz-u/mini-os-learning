"""Package a verified snapshot; never include a user's persistent fs.img."""
import argparse
import hashlib
import json
import pathlib
import shutil
import subprocess
import sys
import tarfile

ROOT = pathlib.Path(__file__).resolve().parents[1]

def main():
    global ROOT
    parser = argparse.ArgumentParser()
    parser.add_argument("version", choices=["v0.1.0", "v0.2.0", "v0.3.0", "v0.4.0", "v0.4.1"])
    parser.add_argument("--root", type=pathlib.Path, default=ROOT, help="Snapshot checkout directory")
    args = parser.parse_args()
    ROOT = args.root.resolve()
    commit = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    tagged = subprocess.check_output(["git", "rev-parse", args.version + "^{commit}"], cwd=ROOT, text=True).strip()
    if commit != tagged:
        raise SystemExit("Check out the requested version before packaging")
    for command in [["git", "diff", "--quiet"], ["git", "diff", "--cached", "--quiet"]]:
        if subprocess.call(command, cwd=ROOT) != 0:
            raise SystemExit("Package from a clean tagged checkout")
    folder = ROOT / "build/releases" / args.version
    if folder.exists():
        raise SystemExit("Release staging directory already exists")
    case = "shell" if args.version in ("v0.3.0", "v0.4.0", "v0.4.1") else "T01"
    # Rebuild here so a previous test case cannot be mislabeled as a demo kernel.
    subprocess.run([sys.executable, str(ROOT / "scripts/build.py"), case], cwd=ROOT, check=True)
    if case == "shell":
        subprocess.run([sys.executable, str(ROOT / "scripts/fs_image.py"), "--image", "build/release-initial.img", "--apps", "build/fs-apps", "--force"], cwd=ROOT, check=True)
    folder.mkdir(parents=True, exist_ok=False)
    files = {"kernel.elf": ROOT / "build/kernel.elf", "kernel.bin": ROOT / "build/kernel.bin",
             "opensbi-riscv64.bin": ROOT / "bootloader/opensbi-riscv64.bin",
             "OPENSBI-COPYRIGHT": ROOT / "bootloader/OPENSBI-COPYRIGHT", "LICENSE": ROOT / "LICENSE"}
    if case == "shell":
        files["initial.img"] = ROOT / "build/release-initial.img"
    for name, source in files.items():
        shutil.copyfile(source, folder / name)
    def version(command):
        return subprocess.check_output(command, cwd=ROOT, text=True).splitlines()[0]
    metadata = {"tag": args.version, "commit": commit, "case": case,
                "rust": version(["rustc", "--version"]), "qemu": version(["qemu-system-riscv64", "--version"]),
                "target": "riscv64gc-unknown-none-elf", "machine": "virt", "harts": 1, "ram_mib": 128,
                "entry": "0x80200000", "image": "initial.img" if "initial.img" in files else None}
    (folder / "manifest.json").write_text(json.dumps(metadata, indent=2) + "\n")
    command = "qemu-system-riscv64 -machine virt -m 128M -smp 1 -nographic -bios opensbi-riscv64.bin -device loader,file=kernel.bin,addr=0x80200000"
    if "initial.img" in files:
        command += " -global virtio-mmio.force-legacy=true -drive file=initial.img,if=none,format=raw,id=disk0,cache=writethrough -device virtio-blk-device,drive=disk0"
    (folder / "RUN.txt").write_text("Requires Linux QEMU (4.2.1 verified). Extract and run inside this directory:\n\n" + command + "\n\nSource: https://github.com/chensz-u/mini-os-learning/tree/" + args.version + "\n")
    sums = [hashlib.sha256(p.read_bytes()).hexdigest() + "  " + p.name for p in sorted(folder.iterdir())]
    (folder / "SHA256SUMS").write_text("\n".join(sums) + "\n")
    archive = folder.with_name(folder.name + ".tar.gz")
    with tarfile.open(archive, "w:gz") as tar:
        tar.add(folder, arcname=folder.name)
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    archive.with_name(archive.name + ".sha256").write_text(digest + "  " + archive.name + "\n")
    print(archive)

if __name__ == "__main__":
    main()
