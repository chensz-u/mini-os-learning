CASE ?= shell
PYTHON ?= python3
FORCE ?= 0
.PHONY: doctor build run test upgrade-test io-error-test debug fs-image fs-update host-test fmt docs
doctor:
	$(PYTHON) scripts/doctor.py
build:
	$(PYTHON) scripts/build.py $(CASE)
run: build
	$(PYTHON) scripts/run.py $(CASE)
test:
	$(PYTHON) scripts/test.py $(if $(filter shell,$(CASE)),all,$(CASE))
upgrade-test:
	$(PYTHON) scripts/test_upgrade.py
io-error-test:
	$(PYTHON) scripts/probe_io_error.py
# Keep fs-pack's shared cache and failure-injection fixtures isolated.
host-test:
	cargo test --locked -p mini-abi -p learning-core
	cargo test --locked -p easy-fs --lib --test journal
	cargo test --locked -p mini-vfs --lib -- --test-threads=1
	cargo test --locked -p mini-vfs --lib --features mapped-pages mapped_writeback -- --test-threads=1
	cargo test --locked -p fs-pack -- --test-threads=1
	cargo test --locked -p fs-pack --features directory-test --test directories failures -- --test-threads=1
	cargo test --locked -p fs-pack --features directory-test --test directories parent_index_preparation -- --test-threads=1
	$(PYTHON) scripts/test_harness.py
	$(PYTHON) labs/L19/check.py labs/L19/solution.py
	$(PYTHON) labs/L20/check.py labs/L20/solution.py
	$(PYTHON) scripts/test_frame_rollback.py
	$(PYTHON) scripts/test_vm_acceptance.py
	$(PYTHON) scripts/test_kernel_acceptance.py
	$(PYTHON) scripts/test_fs_update.py
	$(PYTHON) scripts/test_build_outputs.py
	$(PYTHON) scripts/test_unlink_acceptance.py
	$(PYTHON) scripts/test_directory_acceptance.py
	$(PYTHON) scripts/test_directory_shell_acceptance.py
debug: build
	$(PYTHON) scripts/run.py $(CASE) --debug
fmt:
	cargo fmt -p mini-os -p mini-user -p mini-abi -p learning-core -p easy-fs -p mini-vfs -p fs-pack -- --check
docs:
	$(PYTHON) scripts/check_docs.py
fs-image:
	$(PYTHON) scripts/build.py shell
	$(PYTHON) scripts/fs_image.py --apps build/fs-apps $(if $(filter 1,$(FORCE)),--force,)
fs-update:
	$(PYTHON) scripts/build.py shell
	$(PYTHON) scripts/fs_image.py --apps build/fs-apps --update

# ArceOS uses its own pinned toolchain. Keep the original default target and
# course commands above so every lesson remains runnable.
ARCEOS := migration/arceos
.PHONY: arceos arceos-disk arceos-journal arceos-host-test arceos-test arceos-recovery
arceos:
	$(PYTHON) $(ARCEOS)/shell.py
arceos-disk:
	$(PYTHON) $(ARCEOS)/disk_shell.py
arceos-journal:
	$(PYTHON) $(ARCEOS)/journal_shell.py
arceos-host-test:
	$(PYTHON) -m unittest discover -s $(ARCEOS) -p 'test_*.py'
	bash $(ARCEOS)/env.sh cargo fmt --manifest-path $(ARCEOS)/Cargo.toml -- --check
	bash $(ARCEOS)/env.sh cargo fmt --manifest-path $(ARCEOS)/rust-user/Cargo.toml -- --check
arceos-recovery:
	$(PYTHON) $(ARCEOS)/journal_shell.py --check
arceos-test:
	PYTHON="$(PYTHON)" bash $(ARCEOS)/verify.sh
