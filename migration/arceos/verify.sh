#!/usr/bin/env bash
# Run the same migration checks locally and on CI. Each build reuses the
# output filename, so save its kernel before running the next command.
set -euo pipefail
cd "$(dirname "$0")/../.."
mkdir -p build/arceos-ci
archive=$(mktemp -d build/arceos-ci/run-XXXXXXXX)
echo "ArceOS evidence: $archive"

run_case() {
    local name=$1 script=$2 status=0 file
    shift 2
    local dest="$archive/$name"
    mkdir "$dest"
    printf '%s\n' "$script" "$@" > "$dest/command.txt"
    echo "== $name =="
    "${PYTHON:-python3}" "migration/arceos/$script" "$@" || status=$?
    printf '%s\n' "$status" > "$dest/exit.txt"
    for file in build/arceos/{*.log,*result.json,arceos_riscv64-qemu-virt.elf,arceos_riscv64-qemu-virt.bin}; do
        if [[ -f "$file" && ! -L "$file" && "$file" -nt "$dest/command.txt" ]]; then
            cp -- "$file" "$dest/"
        fi
    done
    return "$status"
}

run_case cow check.py
run_case cow-audit check.py --allocation-audit
run_case eager-audit check.py --allocation-audit --eager-fork
run_case shell shell.py --check
run_case disk disk_shell.py --check
run_case journal journal_shell.py --check
# Validate the archived serial files against the recovery exercise.
"${PYTHON:-python3}" labs/L20/observe.py labs/L20/solution.py \
    "$archive/journal/journal-result.json" | tee "$archive/journal/lab20.txt"
run_case upgrade disk_upgrade.py
run_case io io_audit.py
run_case mmap-eager io_audit.py --case mmap --eager-fork
run_case ipc-eager io_audit.py --case ipc --eager-fork
run_case shared shared_audit.py
run_case shared-eager shared_audit.py --eager-fork
run_case sync shared_audit.py --sync
