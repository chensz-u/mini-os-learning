"""Fetch a pinned official OpenSBI release; never replace the legacy firmware."""
import hashlib
import io
from pathlib import Path
import tarfile
import urllib.request

ROOT = Path(__file__).resolve().parents[2]
URL = "https://github.com/riscv-software-src/opensbi/releases/download/v1.3/opensbi-1.3-rv-bin.tar.xz"
ARCHIVE_SHA256 = "5999cd5b83459cd8d4763e1e16d4c60d1364589ae162221a27288c4bb51e954d"
FIRMWARE_SHA256 = "6d4d2eacb5b98a15027fae578d84358dcc4505f1c2cb9411aa97a711147ce719"
FIRMWARE = ROOT / "build/arceos/opensbi-v1.3.bin"


def main():
    if FIRMWARE.exists() and hashlib.sha256(FIRMWARE.read_bytes()).hexdigest() == FIRMWARE_SHA256:
        print("OpenSBI v1.3 already verified")
        return
    with urllib.request.urlopen(URL, timeout=60) as response:
        archive = response.read()
    if hashlib.sha256(archive).hexdigest() != ARCHIVE_SHA256:
        raise ValueError("OpenSBI archive hash mismatch")
    with tarfile.open(fileobj=io.BytesIO(archive), mode="r:xz") as tar:
        with tar.extractfile("opensbi-1.3-rv-bin/share/opensbi/lp64/generic/firmware/fw_jump.bin") as stream:
            data = stream.read()
    if hashlib.sha256(data).hexdigest() != FIRMWARE_SHA256:
        raise ValueError("OpenSBI firmware hash mismatch")
    FIRMWARE.parent.mkdir(parents=True, exist_ok=True)
    FIRMWARE.write_bytes(data)
    print("OpenSBI v1.3 downloaded and verified")


if __name__ == "__main__":
    main()
