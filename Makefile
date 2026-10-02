CASE ?= shell
PYTHON ?= python3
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
	cargo test -p learning-core
debug: build
	$(PYTHON) scripts/run.py $(CASE) --debug
fmt:
	cargo fmt --all -- --check
docs:
	$(PYTHON) scripts/check_docs.py
fs-image: build
	$(PYTHON) scripts/fs_image.py
