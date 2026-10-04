"""Twelve fresh target boots; same source and sequence, only fork strategy differs."""
import argparse
import hashlib
import json
import os
import pathlib
import shutil
from test import ROOT, run
from vm_acceptance import rows


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", type=pathlib.Path, default=ROOT / "build/fork-comparison")
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    original = dict(os.environ)
    target = original.get("CARGO_TARGET_DIR", str(ROOT / "target-v05-comparison"))
    rules = json.loads((ROOT / "tests/cases.json").read_text())["T23"]
    records = []
    try:
        for pages in [4, 16]:
            for written in [0, pages // 2, pages]:
                pair = []
                for mode in ["cow", "eager"]:
                    os.environ.update(FORK_MODE=mode, CARGO_TARGET_DIR=target + "-" + mode,
                                      MINI_OS_BENCH_PAGES=str(pages), MINI_OS_BENCH_WRITTEN=str(written))
                    run("T23", rules)
                    name = f"{mode}-{pages}-{written}"
                    log = ROOT / "tests/logs/T23.log"
                    shutil.copy2(log, args.out / (name + ".log"))
                    text = log.read_text()
                    digest = lambda p: hashlib.sha256(p.read_bytes()).hexdigest()
                    data = dict(mode=mode, pages=pages, written=written,
                                log=name + ".log", log_sha256=digest(log),
                                kernel_sha256=digest(ROOT / "build/kernel.elf"),
                                user_sha256=digest(ROOT / "build/apps/vmbench"),
                                fork=rows(text, r"^USER vmbench fork pages=(\d+) written=(\d+) bytes=(\d+) data_delta=(\d+) table_delta=(\d+) mode=(\d+)$")[0],
                                writes=rows(text, r"^USER vmbench writes pages=(\d+) written=(\d+) copies=(\d+) data=(\d+) tables=(\d+) peak=(\d+) mode=(\d+)$")[0],
                                recovered=rows(text, r"^USER vmbench recovered pages=(\d+) written=(\d+) frames=(\d+) heap=(\d+) data=(\d+) tables=(\d+) mode=(\d+)$")[0])
                    pair.append(data); records.append(data)
                    (args.out / "results.json").write_text(json.dumps(records, indent=2))
                assert pair[0]["user_sha256"] == pair[1]["user_sha256"], "different user program in mode pair"
        print("fork comparison: 12 boots verified, identical user ELF within every pair")
    finally:
        os.environ.clear(); os.environ.update(original)


if __name__ == "__main__": main()
