"""Run the L18 baseline, genuine runtime RED, solution GREEN on a local disposable clone."""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
BASELINE = "ba2795a6fc7d530c0dd1b60c818de92618eb3846"


def main():
    logs = ROOT / "tests/logs"
    logs.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="minios-L18-") as folder:
        folder = Path(folder)
        clone = folder / "source"
        env = dict(os.environ, CARGO_TARGET_DIR=str(folder / "lab-target"), CARGO_BUILD_JOBS="1")
        subprocess.run(["git", "clone", "--quiet", "--no-hardlinks", "--no-checkout",
                        str(ROOT), str(clone)], check=True)
        subprocess.run(["git", "checkout", "--quiet", "--detach", BASELINE], cwd=clone, check=True)
        for stage in ["baseline", "starter", "solution"]:
            if stage != "baseline":
                patch = ROOT / "labs/L18" / f"{stage}.patch"
                subprocess.run(["git", "apply", "--check", str(patch)], cwd=clone, check=True)
                subprocess.run(["git", "apply", str(patch)], cwd=clone, check=True)
            with (logs / f"L18-{stage}-build.log").open("w") as output:
                result = subprocess.run([sys.executable, "scripts/test.py", "T17"],
                                        cwd=clone, env=env, stdout=output, stderr=subprocess.STDOUT)
            log = clone / "tests/logs/T17.log"
            text = log.read_text() if log.exists() else ""
            if stage == "starter":
                if result.returncode == 0 or not all(x in text for x in ["USER PANIC", "left: -38", "right: -10"]):
                    raise AssertionError("L18 starter must fail at missing blocking wait, not compilation")
            elif result.returncode != 0:
                raise AssertionError(f"L18 {stage}: failed, inspect saved build log")
            shutil.copyfile(log, logs / f"L18-{stage}.log")
            print(f"L18 {stage}: {'expected runtime failure' if stage == 'starter' else 'passed'}", flush=True)
        subprocess.run(["git", "diff", "--exit-code"], cwd=clone, check=True)
    print("L18: baseline GREEN -> starter RED -> solution GREEN; source restored")


if __name__ == "__main__":
    main()
