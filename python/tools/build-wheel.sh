#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
uv run --no-sync python -m tools.materials --check
flags=()
if [[ "$(uname -s)" == Linux ]]; then
    # Lambda's Python 3.12 runtime uses glibc 2.34. Compile GEOS for the same target.
    export PATH="$(.venv/bin/python -c 'import ziglang; print(ziglang.__path__[0])'):$PATH"
    flags+=(--zig --compatibility manylinux_2_34)
fi
rm -f native/target/wheels/atlas_native-*.whl
uv run --no-sync maturin build --manifest-path native/Cargo.toml --locked --release -i .venv/bin/python "${flags[@]}"
uv pip install --no-deps --reinstall native/target/wheels/atlas_native-*.whl
