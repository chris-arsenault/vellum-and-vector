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

.PHONY: ci check check-python check-fast build native-wheel science test test-unit test-science test-host
.PHONY: lint lint-python format format-check typecheck test-architecture test-rust rust-check test-perf local-topo
ci check check-python check-fast: lint format-check typecheck test

build native-wheel science: python/.venv/.kernels

# Python is installed editable. Only shared native sources can invalidate the wheel.
KERNEL_INPUTS = $(shell find crates/atlas-chance crates/atlas-hpc crates/atlas-map crates/atlas-catalogue crates/atlas-publication crates/atlas-materials crates/atlas-names crates/atlas-spatial crates/atlas-raster -type f)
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
	python/native/src/lib.rs python/native/src/science.rs python/native/src/landforms.rs python/native/src/surface.rs python/native/src/measure.rs python/native/src/forms.rs python/native/src/dynamics.rs $(addprefix python/native/src/,authoring.rs catalogues.rs contracts.rs overlays.rs raster.rs regions.rs vector.rs) $(KERNEL_INPUTS)
	bash python/tools/build-wheel.sh
	@python/.venv/bin/python -c 'import atlas_native as n; assert not hasattr(n, "NativeDraft")'
	@touch "$@"

lint: test-architecture lint-python

lint-python: python/.venv/.dependencies
	cd python && .venv/bin/ruff check
	cd python && .venv/bin/python -m tools.boundaries
	cd python && .venv/bin/python -m tools.materials --check

test-architecture:
	scripts/arch check

format: python/.venv/.dependencies
	cd python && .venv/bin/ruff format

format-check: python/.venv/.dependencies
	cd python && .venv/bin/ruff format --check

typecheck: build
	cd python && .venv/bin/pyright
	cd python && .venv/bin/basedpyright -p any.json

test test-unit: test-science test-host

test-science: build
	scripts/science test $(PYTEST_ARGS)

# Maps, hosts, editing, contracts and tools.
test-host: build
	cd python && PATH="$(CURDIR)/python/.venv/bin:$$PATH" python -m pytest --ignore=tests/copperhead

test-rust:
	cargo +$(NATIVE_RUST_TOOLCHAIN) test --locked
	cargo +$(NATIVE_RUST_TOOLCHAIN) test --locked --manifest-path tools/arch/Cargo.toml

# cargo fmt reads the whole workspace unless it is given names.
SHARED_CRATES = $(filter-out atlas-generation-v2,$(notdir $(patsubst %/Cargo.toml,%,$(wildcard crates/*/Cargo.toml))))
rust-check: test-rust
	cargo +$(NATIVE_RUST_TOOLCHAIN) fmt --package $(SHARED_CRATES) --check
	cargo +$(NATIVE_RUST_TOOLCHAIN) fmt --manifest-path python/native/Cargo.toml --check
	cargo +$(NATIVE_RUST_TOOLCHAIN) fmt --manifest-path tools/arch/Cargo.toml --check
	cargo +$(NATIVE_RUST_TOOLCHAIN) clippy --locked --all-targets -- -D warnings
	cargo +$(NATIVE_RUST_TOOLCHAIN) clippy --locked --manifest-path tools/arch/Cargo.toml --all-targets -- -D warnings

test-perf:
	cargo +$(NATIVE_RUST_TOOLCHAIN) bench --locked -p atlas-hpc --bench collections

local-topo:
	@scripts/local-atlas.sh topo $(if $(MAPS),--maps $(MAPS))

.PHONY: build-lan test-browser local-up local-down local-world local-region local-rerun local-sql local-profile test-postgis
build-lan: build
	pnpm --dir frontend build

test-browser: build
	pnpm --dir frontend test:browser

test-postgis: build
	cd python && .venv/bin/python -m tools.postgis
	cd python && .venv/bin/python -m tools.geology_check

test-python-hosts: build
	cd python && .venv/bin/python -m tools.hosts

local-up: build-lan
	scripts/local-atlas.sh up

local-down local-sql local-profile:
	@scripts/local-atlas.sh $(@:local-%=%)

local-world: build
	scripts/local-atlas.sh world

local-region: build
	@scripts/local-atlas.sh region --at "$(AT)" --width "$(WIDTH)" --name "$(NAME)" $(if $(PARENT),--parent "$(PARENT)")

local-rerun: build
	@scripts/local-atlas.sh rerun "$(MAP)" --from "$(FROM)" $(if $(THROUGH),--through "$(THROUGH)")

.PHONY: contracts build-hosts check-web
build-hosts:
	bash python/tools/build-wheel.sh --release
	bash python/tools/package.sh

# Regenerate the TypeScript contracts and the rock values used by the Rust crates.
contracts: build
	cd python && .venv/bin/python -m tools.materials
	cd python && .venv/bin/python tools/contracts.py

check-web: build
	pnpm lint
	pnpm exec prettier --check packages '*.json' '*.ts' '*.yaml'
	cd frontend && pnpm exec prettier --check src '*.ts' '*.json' index.html
	pnpm typecheck
	pnpm --dir frontend run test
	pnpm exec vitest run -c vitest.architecture.config.ts
	cd python && .venv/bin/python tools/contracts.py --check

else
$(error Choose ENGINE=copperhead or ENGINE=v2)
endif
