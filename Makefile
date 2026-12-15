.PHONY: ci check-fast test-unit lint format format-check typecheck test test-architecture test-perf test-browser terraform-fmt-check build dev rust-check test-rust contracts wasm-engine build-lan test-postgis local-up local-down local-world local-region local-rerun local-profile

NATIVE_RUST_TOOLCHAIN := stable
WASM_RUST_TOOLCHAIN := nightly-2026-11-14
WASM_BINDGEN_VERSION = $(shell awk '/^name = "wasm-bindgen"$$/ { getline; gsub(/"/, "", $$3); print $$3; exit }' Cargo.lock)

ci: lint format-check typecheck test test-architecture rust-check terraform-fmt-check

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

typecheck: wasm-engine
	pnpm typecheck

test: wasm-engine
	pnpm --dir frontend run test

# Generation uses the typed-array structures and bands, not object, Map or comparator
# substitutes; a finding names the site and its replacement.
test-architecture:
	pnpm exec vitest run -c vitest.architecture.config.ts
	cargo +$(NATIVE_RUST_TOOLCHAIN) clippy --workspace --lib -- -D clippy::disallowed_types
	cargo +$(NATIVE_RUST_TOOLCHAIN) test --workspace --doc

contracts:
	cargo +$(NATIVE_RUST_TOOLCHAIN) run -p atlas-host --bin export_contracts
	pnpm exec prettier --write packages/map/src/generated.ts packages/map/src/generatedEditing.ts packages/map/src/generatedStructure.ts packages/map/src/generatedGeography.ts packages/map/src/generatedAuthoring.ts packages/map/src/generatedCatalogues.ts

wasm-engine:
	@command -v em++ >/dev/null || { echo 'Activate Emscripten SDK 6.0.10 before building the browser engine.' >&2; exit 1; }
	@bindgen_dir=""; \
	  for dir in "$$PWD/target/ci-tools/bin" "/usr/local/bin"; do \
	    if [ -x "$$dir/wasm-bindgen" ] && [ "$$("$$dir/wasm-bindgen" --version 2>/dev/null)" = "wasm-bindgen $(WASM_BINDGEN_VERSION)" ]; then \
	      bindgen_dir="$$dir"; \
	      break; \
	    fi; \
	  done; \
	  if [ -n "$$bindgen_dir" ]; then PATH="$$bindgen_dir:$$PATH"; fi; \
	  version=$$(wasm-bindgen --version 2>/dev/null); \
	  if [ "$$version" != "wasm-bindgen $(WASM_BINDGEN_VERSION)" ]; then \
	    echo "Browser engine requires wasm-bindgen $(WASM_BINDGEN_VERSION) from Cargo.lock. Found: $${version:-missing}." >&2; \
	    exit 1; \
	  fi; \
	  PATH="$$PATH" cargo +$(WASM_RUST_TOOLCHAIN) build -Zbuild-std=std,panic_abort -p atlas-host --bin atlas_browser --release --target wasm32-unknown-emscripten
	mkdir -p packages/engine/dist
	cp target/wasm32-unknown-emscripten/release/atlas_browser.js target/wasm32-unknown-emscripten/release/atlas_browser.wasm target/wasm32-unknown-emscripten/release/atlas_browser.d.ts packages/engine/dist/

test-rust:
	cargo +$(NATIVE_RUST_TOOLCHAIN) test --workspace

rust-check:
	cargo +$(NATIVE_RUST_TOOLCHAIN) fmt --all --check
	cargo +$(NATIVE_RUST_TOOLCHAIN) clippy --workspace --all-targets -- -D warnings
	cargo +$(WASM_RUST_TOOLCHAIN) check -Zbuild-std=std,panic_abort --workspace --lib --target wasm32-unknown-emscripten
	cargo +$(NATIVE_RUST_TOOLCHAIN) test --workspace

# Native collection and V2 workload measurements, printed by the release benchmark.
test-perf:
	cargo +$(NATIVE_RUST_TOOLCHAIN) bench --locked -p atlas-hpc --bench collections
	cargo +$(NATIVE_RUST_TOOLCHAIN) bench --locked -p atlas-generation-v2 --bench geology

browser-fixture:
	cargo +$(NATIVE_RUST_TOOLCHAIN) run -p atlas-host --example browser_fixture

test-browser:
	pnpm --dir frontend run test:browser

terraform-fmt-check:
	terraform fmt -check -recursive infrastructure/terraform/

build:
	pnpm build

# Run on Linux with CMake and a C++ compiler for bundled GEOS; Docker packages outputs.
build-lan: wasm-engine
	cargo +$(NATIVE_RUST_TOOLCHAIN) build -p atlas-host --release --bin atlas_server
	mkdir -p atlas/dist
	cp target/release/atlas_server atlas/dist/atlas_server
	pnpm --dir frontend run build

test-postgis:
	cargo +$(NATIVE_RUST_TOOLCHAIN) test -p atlas-host --features integration-tests --test postgres_maps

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
