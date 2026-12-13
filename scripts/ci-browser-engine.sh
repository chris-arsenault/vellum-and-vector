#!/usr/bin/env bash
set -euo pipefail

# Run once inside shared CI, after its Rust cache restore. The frontend needs
# this artifact for typechecking and bundling, even with browser tests disabled.
sudo apt-get update
sudo apt-get install -y cmake ninja-build
# A fresh install changes rust-src mtimes and invalidates the restored build-std graph.
nightly=nightly-2026-11-14
if ! rustup component list --toolchain "$nightly" --installed 2>/dev/null | grep -qx 'rust-src'; then
  rustup toolchain install "$nightly" --profile minimal --component rust-src
fi
cargo install wasm-bindgen-cli --version 0.2.130 --locked --root "$PWD/target/ci-tools"
export PATH="$PWD/target/ci-tools/bin:$PATH"
atlas_sdk_directory="${RUNNER_TEMP:?CI runner temporary directory}/emsdk-6.0.10"
curl -fsSL https://github.com/emscripten-core/emsdk/archive/refs/tags/6.0.10.tar.gz |
  tar -xz -C "$RUNNER_TEMP"
"$atlas_sdk_directory/emsdk" install 6.0.10
"$atlas_sdk_directory/emsdk" activate 6.0.10
source "$atlas_sdk_directory/emsdk_env.sh"
make wasm-engine
