#!/usr/bin/env bash
# The same CPython 3.12 package runs on the LAN image and in the API Lambda.
set -euo pipefail
cd "$(dirname "$0")/../.."
root=$PWD
dist=$root/atlas/dist
mkdir -p "$dist" target/lambda
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
(
  cd python
  uv export --locked --no-dev --no-emit-project --format requirements-txt >"$stage/requirements.txt"
  uv pip install --require-hashes --target "$stage/runtime" --python-version 3.12 \
    --python-platform x86_64-manylinux_2_34 --only-binary :all: -r "$stage/requirements.txt"
  uv pip install --no-deps --target "$stage/runtime" --python-version 3.12 \
    --python-platform x86_64-manylinux_2_34 native/target/wheels/atlas_native-*.whl
  cp -R src/atlas "$stage/runtime/"
)
find "$stage/runtime" -type d -name __pycache__ -prune -exec rm -r {} +
rm -rf "$stage/runtime/bin"
install -m 755 "$1" "$stage/runtime/atlas_generation"
strip "$stage/runtime/atlas_generation"
cp crates/atlas-host/certs/rds-global-bundle.pem "$stage/runtime/"
chmod -R a+rX "$stage/runtime"
rm -f target/lambda/atlas_api.zip
(cd "$stage/runtime" && zip -q -r "$root/target/lambda/atlas_api.zip" .)
# Each package ships only its own native executable.
install -m 755 "$2" "$stage/runtime/atlas_stage"
strip "$stage/runtime/atlas_stage"
rm -f target/lambda/atlas_worker.zip
(cd "$stage/runtime" && zip -q -r "$root/target/lambda/atlas_worker.zip" . -x atlas_generation)
rm "$stage/runtime/atlas_stage"
rm -rf "$dist/python"
mv "$stage/runtime" "$dist/python"
