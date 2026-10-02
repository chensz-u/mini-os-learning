CASE ?= shell
PYTHON ?= python3
FORCE ?= 0
.PHONY: doctor build run test debug fs-image host-test fmt docs
doctor:
	$(PYTHON) scripts/doctor.py
build:
	$(PYTHON) scripts/build.py $(CASE)
run: build
	$(PYTHON) scripts/run.py $(CASE)
test:
	$(PYTHON) scripts/test.py $(if $(filter shell,$(CASE)),all,$(CASE))
host-test:
	cargo test --locked -p learning-core -p fs-pack
	$(PYTHON) scripts/test_harness.py
debug: build
	$(PYTHON) scripts/run.py $(CASE) --debug
fmt:
	cargo fmt -p mini-os -p mini-user -p mini-abi -p learning-core -p fs-pack -- --check
docs:
	$(PYTHON) scripts/check_docs.py
fs-image:
	$(PYTHON) scripts/build.py shell
	$(PYTHON) scripts/fs_image.py --apps build/fs-apps $(if $(filter 1,$(FORCE)),--force,)
