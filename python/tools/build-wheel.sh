#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
root="$(dirname "$PWD")"
case "${1:-}" in
    "")
        # Never put a development wheel in the directory used for deployment.
        export UV_PROJECT_ENVIRONMENT="$PWD/.venv"
        out="$root/.artifacts/copperhead/wheels"
        flags=(--target-dir "$root/.artifacts/copperhead/target")
        ;;
    --release)
        export UV_PROJECT_ENVIRONMENT="$root/.artifacts/release/.venv"
        out="$root/.artifacts/release/wheels"
        flags=()
        ;;
    --v2)
        export UV_PROJECT_ENVIRONMENT="$root/.artifacts/v2/.venv"
        out="$root/.artifacts/v2/wheels"
        flags=(--features v2)
        ;;
    *) echo "Usage: $0 [--release|--v2]" >&2; exit 2 ;;
esac
py="$UV_PROJECT_ENVIRONMENT/bin/python"
if [[ ${1:-} == --v2 ]]; then
    uv sync --locked --inexact --group v2
    uv run --no-sync python -m tools.materials --check
elif [[ ${1:-} == --release ]]; then
    uv sync --locked --group release
fi
if [[ $# -gt 0 ]]; then
    if [[ "$(uname -s)" == Linux ]]; then
        # Lambda's Python 3.12 runtime uses glibc 2.34. Compile GEOS for the same target.
        export PATH="$("$py" -c 'import ziglang; print(ziglang.__path__[0])'):$PATH"
        flags+=(--zig --compatibility manylinux_2_34)
    fi
elif [[ ! -x "$py" ]]; then
    uv sync --locked --group science
fi
rm -f "$out"/atlas_native-*.whl
uv run --no-sync maturin build --manifest-path native/Cargo.toml --locked --release \
    -i "$py" --out "$out" "${flags[@]}"
uv pip install --python "$py" --no-deps --reinstall "$out"/atlas_native-*.whl
