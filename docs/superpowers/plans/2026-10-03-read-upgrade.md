# Read validation and upgrade verification implementation plan

> **For agentic workers:** Use subagent-driven-development with test-first implementation and independent spec/quality reviews.

**Goal:** Correct zero-byte read errors and demonstrate safe upgrading of a real old disk without touching user data.
**Architecture:** Keep existing syscall ABI/error precedence; validate fd before returning zero. A Python integration runner builds historical source in a temporary directory and boots only dedicated images.
**Tech Stack:** Rust1.85, existing RISC-V64/QEMU, Python standard library.

- [x] Add fscheck assertions for invalid/closed/write-only fd zero reads and valid file/stdin zero reads with unchanged offset. Run T12 and capture intended assertion failure.
- [x] Move zero-length handling to after fd/permission validation, keeping stdin zero non-consuming. Run T12 green and full machine regressions.
- [x] Add scripts/test_upgrade.py and explicit make upgrade-test; verify old shell data -> new kernel/old programs -> offline update -> new programs/data -> restart. Use a temporary clone/image and timeout cleanup only own QEMU.
- [x] Fix troubleshooting update guidance and document TASKINFO physical-slot pagination. Record only actual evidence.
- [ ] Run host-test/fmt/docs and upgrade test serially at low priority, get spec then quality review, commit/push and check CI. Never retag v0.4.0 or rebuild user's image.
