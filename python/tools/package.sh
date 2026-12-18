#!/usr/bin/env bash
# The same CPython 3.12 package runs on the LAN image and in the API Lambda.
set -euo pipefail
case "${1:-}" in
    "") engine=release ;;
    --v2) engine=v2 ;;
    *) echo "Usage: $0 [--v2]" >&2; exit 2 ;;
esac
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
    --python-platform x86_64-manylinux_2_34 "$root/.artifacts/$engine"/wheels/atlas_native-*.whl
  cp -R src/atlas "$stage/runtime/"
  mkdir -p "$stage/runtime/atlas/hosts/migrations"
  cp ../db/migrations/*.sql "$stage/runtime/atlas/hosts/migrations/"
)
find "$stage/runtime" -type d \( -name __pycache__ -o -name tests \) -prune -exec rm -r {} +
rm -rf "$stage/runtime/bin"
cp python/certs/rds-global-bundle.pem "$stage/runtime/"
chmod -R a+rX "$stage/runtime"
# The shared scientific stack and the application each fit a Lambda upload.
# Keep the LAN distribution complete, including the same numerical wheels.
rm -f target/lambda/{atlas_api,atlas_science}.zip
mkdir -p "$stage/science/python"
mv "$stage/runtime"/{numpy,scipy}* "$stage/science/python/"
(cd "$stage/science" && zip -q -r "$root/target/lambda/atlas_science.zip" python)
(cd "$stage/runtime" && zip -q -r "$root/target/lambda/atlas_api.zip" .)
cp target/lambda/atlas_api.zip target/lambda/atlas_worker.zip
mv "$stage/science/python/"* "$stage/runtime/"
rm -rf "$dist/python"
mv "$stage/runtime" "$dist/python"
