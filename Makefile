.DEFAULT_GOAL := ci
NATIVE_RUST_TOOLCHAIN := stable
ENGINE ?= copperhead

.PHONY: dev terraform-fmt-check
dev:
	pnpm dev

terraform-fmt-check:
	terraform fmt -check -recursive infrastructure/terraform/

ifeq ($(ENGINE),v2)
include Makefile.v2
else ifeq ($(ENGINE),copperhead)
export UV_PROJECT_ENVIRONMENT := $(CURDIR)/python/.venv

.PHONY: ci check check-python check-fast build native-wheel science test test-unit test-science
.PHONY: lint lint-python format format-check typecheck test-architecture test-rust rust-check test-perf local-topo
ci check check-python check-fast: lint format-check typecheck test
build native-wheel science: python/.venv/.kernels

# Python is installed editable. Only shared native sources can invalidate the wheel.
KERNEL_INPUTS = $(shell find crates/atlas-chance crates/atlas-hpc crates/atlas-map crates/atlas-catalogue -type f)
# An exact uv sync may remove packages installed outside the lockfile.
ifeq ($(wildcard python/.venv/lib/python*/site-packages/atlas_native/__init__.py),)
.PHONY: python/.venv/.kernels
endif
ifeq ($(wildcard python/.venv/lib/python*/site-packages/rasterio/__init__.py),)
.PHONY: python/.venv/.dependencies
endif

python/.venv/.dependencies: python/pyproject.toml python/uv.lock python/.python-version
	cd python && uv sync --locked --group science
	@touch "$@"

python/.venv/.kernels: python/.venv/.dependencies python/tools/build-wheel.sh Cargo.toml \
	python/native/Cargo.toml python/native/Cargo.lock python/native/pyproject.toml python/native/atlas_native.pyi \
	python/native/src/lib.rs python/native/src/science.rs python/native/src/landforms.rs python/native/src/surface.rs python/native/src/measure.rs python/native/src/forms.rs python/native/src/dynamics.rs $(KERNEL_INPUTS)
	bash python/tools/build-wheel.sh
	@python/.venv/bin/python -c 'import atlas_native as n; assert not hasattr(n, "NativeDraft")'
	@touch "$@"

lint: test-architecture lint-python

lint-python: python/.venv/.dependencies
	cd python && .venv/bin/ruff check

test-architecture:
	scripts/arch check

format: python/.venv/.dependencies
	cd python && .venv/bin/ruff format

format-check: python/.venv/.dependencies
	cd python && .venv/bin/ruff format --check

typecheck: build
	cd python && .venv/bin/pyright
	cd python && .venv/bin/basedpyright -p any.json

test test-unit test-science: build
	scripts/science test $(PYTEST_ARGS)

test-rust:
	cargo +$(NATIVE_RUST_TOOLCHAIN) test --locked
	cargo +$(NATIVE_RUST_TOOLCHAIN) test --locked --manifest-path tools/arch/Cargo.toml

rust-check: test-rust
	cargo +$(NATIVE_RUST_TOOLCHAIN) fmt --check
	cargo +$(NATIVE_RUST_TOOLCHAIN) fmt --manifest-path tools/arch/Cargo.toml --check
	cargo +$(NATIVE_RUST_TOOLCHAIN) clippy --locked --all-targets -- -D warnings
	cargo +$(NATIVE_RUST_TOOLCHAIN) clippy --locked --manifest-path tools/arch/Cargo.toml --all-targets -- -D warnings

test-perf:
	cargo +$(NATIVE_RUST_TOOLCHAIN) bench --locked -p atlas-hpc --bench collections

local-topo:
	@scripts/local-atlas.sh topo $(if $(MAPS),--maps $(MAPS))

# These operations require a complete map generator.
.PHONY: contracts build-lan build-hosts test-postgis test-browser test-python-hosts test-python-stages test-python-gis local-up local-down local-sql local-world local-region local-rerun local-profile
contracts build-lan build-hosts test-postgis test-browser test-python-hosts test-python-stages test-python-gis local-up local-down local-sql local-world local-region local-rerun local-profile:
	@echo "Copperhead cannot run $@ yet. For the V2 host use make ENGINE=v2 $@." >&2
	@exit 2

else
$(error Choose ENGINE=copperhead or ENGINE=v2)
endif
