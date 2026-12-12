"""Check tutorial completeness and local links; GitHub renders Mermaid separately."""
import pathlib
import re
import subprocess
from urllib.parse import unquote

ROOT = pathlib.Path(__file__).resolve().parents[1]

def main():
    errors = []
    lessons = sorted((ROOT / "docs/lessons").glob("*.md"))
    if [p.name[:2] for p in lessons] != [f"{n:02}" for n in range(22)]:
        errors.append("Expected exactly lessons 00 through 21")
    labs = range(1, 22)
    for n in labs:
        if not (ROOT / f"labs/L{n:02}/README.md").is_file():
            errors.append(f"Missing lab L{n:02}")
    # L21 starts from the shipping vmstat program. Broken context would
    # prevent students from reaching the two methods they need to implement.
    if subprocess.run(["git", "apply", "--check", "labs/L21/starter.patch"], cwd=ROOT).returncode:
        errors.append("L21 starter no longer applies to the current vmstat relay")
    files = [ROOT / n for n in ["README.md", "CHANGELOG.md", "THIRD_PARTY.md"]]
    files += list((ROOT / "migration/arceos").glob("*.md"))
    files += list((ROOT / "docs").rglob("*.md")) + list((ROOT / "labs").rglob("*.md"))
    diagrams = 0
    for path in files:
        text = path.read_text(encoding="utf-8")
        fences = re.findall(r"^```.*$", text, re.M)
        if len(fences) % 2:
            errors.append(f"{path.relative_to(ROOT)}: unclosed code fence")
        diagrams += len(re.findall(r"^```mermaid\s*$", text, re.M))
        prose = re.sub(r"```.*?```", "", text, flags=re.S)
        for target in re.findall(r"!?\[[^\]]*\]\(([^\s)]+)(?:\s+[^)]*)?\)", prose):
            target = unquote(target.strip("<>").split("#", 1)[0])
            if not target or re.match(r"[a-zA-Z][a-zA-Z0-9+.-]*:", target):
                continue
            if not (path.parent / target).exists():
                errors.append(f"{path.relative_to(ROOT)}: missing link {target}")
    tags = subprocess.check_output(["git", "tag", "--list"], cwd=ROOT, text=True).splitlines()
    # During implementation missing tags can be checked after the final commit.
    import sys
    if "--allow-planned-tags" not in sys.argv:
        for tag in [f"lesson-{n:02}" for n in range(22)] + ["v0.1.0", "v0.2.0", "v0.3.0"]:
            if tag not in tags:
                errors.append(f"Missing Git tag {tag}")
    if errors:
        raise SystemExit("\n".join(errors))
    print(f"docs: {len(lessons)} lessons, {len(labs)} labs, {len(files)} documents, {diagrams} Mermaid blocks; local links valid")

if __name__ == "__main__":
    main()
