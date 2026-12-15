.PHONY: ci check-python native-wheel check-fast test-unit lint format format-check typecheck test test-architecture test-perf test-browser terraform-fmt-check build dev rust-check test-rust contracts build-lan test-postgis local-up local-down local-world local-region local-rerun local-profile

NATIVE_RUST_TOOLCHAIN := stable

ci: check-python lint format-check typecheck test test-architecture rust-check terraform-fmt-check

check-fast:
	cargo +$(NATIVE_RUST_TOOLCHAIN) test --lib -p atlas-generation-v2
	pnpm exec vitest run -c vitest.architecture.config.ts

test-unit:
	cargo +$(NATIVE_RUST_TOOLCHAIN) test --lib -p atlas-hpc -p atlas-chance -p atlas-map -p atlas-publication -p atlas-generation-v2 -p atlas-host

lint:
	pnpm lint

format:
	pnpm format

format-check:
	pnpm exec prettier --check packages '*.json' '*.ts' '*.yaml'
	cd frontend && pnpm exec prettier --check src '*.ts' '*.json' index.html

typecheck:
	pnpm typecheck

test:
	pnpm --dir frontend run test

# Generation uses the typed-array structures and bands, not object, Map or comparator
# substitutes; a finding names the site and its replacement.
test-architecture:
	pnpm exec vitest run -c vitest.architecture.config.ts
	cargo +$(NATIVE_RUST_TOOLCHAIN) clippy --workspace --lib -- -D clippy::disallowed_types
	cargo +$(NATIVE_RUST_TOOLCHAIN) test --workspace --doc

native-wheel:
	cd python && uv sync --locked
	bash python/tools/build-wheel.sh

check-python: native-wheel
	cargo +$(NATIVE_RUST_TOOLCHAIN) fmt --manifest-path python/native/Cargo.toml --check
	cd python && uv run --no-sync ruff check src tests tools native/atlas_native.pyi
	cd python && uv run --no-sync ruff format --check src tests tools native/atlas_native.pyi
	cd python && uv run --no-sync pyright
	cd python && uv run --no-sync basedpyright -p any.json
	cd python && uv run --no-sync python tools/boundaries.py
	cd python && uv run --no-sync python tools/contracts.py --check
	cd python && uv run --no-sync python -m tools.processes --check
	cd python && uv run --no-sync python -m pytest

contracts: native-wheel
	cd python && uv run --locked --inexact python tools/contracts.py
	cd python && uv run --no-sync python -m tools.processes
	cargo +$(NATIVE_RUST_TOOLCHAIN) run -p atlas-host --bin export_contracts
	pnpm exec prettier --write packages/map/src/generated.ts packages/map/src/generatedEditing.ts packages/map/src/generatedStructure.ts packages/map/src/generatedGeography.ts packages/map/src/generatedAuthoring.ts packages/map/src/generatedCatalogues.ts

test-rust:
	cargo +$(NATIVE_RUST_TOOLCHAIN) test --workspace

rust-check:
	cargo +$(NATIVE_RUST_TOOLCHAIN) fmt --all --check
	cargo +$(NATIVE_RUST_TOOLCHAIN) clippy --workspace --all-targets -- -D warnings
	cargo +$(NATIVE_RUST_TOOLCHAIN) test --workspace

# Native collection and V2 workload measurements, printed by the release benchmark.
test-perf:
	cargo +$(NATIVE_RUST_TOOLCHAIN) bench --locked -p atlas-hpc --bench collections
	cargo +$(NATIVE_RUST_TOOLCHAIN) bench --locked -p atlas-generation-v2 --bench geology

test-browser:
	pnpm --dir frontend run test:browser

terraform-fmt-check:
	terraform fmt -check -recursive infrastructure/terraform/

build:
	pnpm build

.PHONY: build-hosts test-python-hosts
build-hosts: native-wheel
	RUSTFLAGS="-Ctarget-cpu=x86-64" cargo lambda build --release --bin atlas_generation --bin atlas_stage
	bash python/tools/package.sh target/lambda/atlas_generation/bootstrap target/lambda/atlas_stage/bootstrap

build-lan: build-hosts
	pnpm --dir frontend run build

test-python-hosts: native-wheel
	cargo +$(NATIVE_RUST_TOOLCHAIN) build -p atlas-host --bin atlas_generation --bin local_atlas
	cd python && uv run --no-sync python -m tools.hosts

.PHONY: test-python-stages
test-python-stages: native-wheel
	cargo +$(NATIVE_RUST_TOOLCHAIN) build -p atlas-host --bin atlas_generation --bin atlas_stage
	cd python && uv run --no-sync python -m tools.stages
	cd python && uv run --no-sync python -m tools.drafts

test-postgis:
	$(MAKE) test-python-gis
	cargo +$(NATIVE_RUST_TOOLCHAIN) test -p atlas-host --features integration-tests --test postgres_maps --test hosted_jobs

dev:
	pnpm dev

# Local atlas for verification (docs/local-atlas.md): database and native server on loopback,
# one kept V2 world and regions selected in physical metres.
# Run these targets directly. The launcher handles
# the local database login. No with-cred, broker unlock, or external credentials are needed.
local-up:
	scripts/local-atlas.sh up

local-down:
	scripts/local-atlas.sh down

.PHONY: local-sql
local-sql:
	@scripts/local-atlas.sh sql

local-world:
	scripts/local-atlas.sh world

local-region:
	@scripts/local-atlas.sh region --at "$(AT)" --width "$(WIDTH)" --name "$(NAME)" $(if $(PARENT),--parent "$(PARENT)")

local-rerun:
	@scripts/local-atlas.sh rerun "$(MAP)" --from "$(FROM)" $(if $(THROUGH),--through "$(THROUGH)") $(if $(PARENT),--parent "$(PARENT)")

.PHONY: local-topo
local-topo:
	@scripts/local-atlas.sh topo $(if $(MAPS),--maps $(MAPS))

local-profile:
	scripts/local-atlas.sh profile $(or $(SECONDS),30)

.PHONY: test-python-gis
test-python-gis: native-wheel
	cd python && uv run --no-sync python -m tools.postgis

.PHONY: test-python-browser
test-python-browser: native-wheel
	pnpm --dir frontend exec vite build --outDir .artifacts/test-postgis --mode browser
	cd python && uv run --no-sync python -m tools.browser
