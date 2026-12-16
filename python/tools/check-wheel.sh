#!/usr/bin/env bash
# Exercise the wheel offline inside the target Python images.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ $# == 0 ]]; then
    make -s -C .. native-wheel
    exec .venv/bin/python -c 'import atlas_native as n; assert hasattr(n, "noise_grid") and not hasattr(n, "NativeDraft")'
fi
[[ "$1" == --v2 ]] || { echo "Usage: $0 [--v2]" >&2; exit 2; }
for image in python:3.12-slim public.ecr.aws/lambda/python:3.12; do
    docker run --rm --network none --entrypoint python -i \
        -v "$PWD/../.artifacts/v2/wheels:/wheels:ro" "$image" - <<'PY'
from array import array
import pathlib
import sys
import zipfile
wheel, = pathlib.Path("/wheels").glob("atlas_native-*.whl")
with zipfile.ZipFile(wheel) as archive:
    archive.extractall("/tmp/atlas")
sys.path.insert(0, "/tmp/atlas")
from atlas_native import noise_grid, profile_drops
v = memoryview(array("d", [0,1]))
assert len(noise_grid(42, "terrain", 1., 2, v, v)) == 32
assert len(profile_drops(v, v, v)) == 8
print(sys.version, wheel.name)
PY
done
