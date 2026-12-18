#!/usr/bin/env bash
set -euo pipefail
case "${1:-}" in
    "") engine=copperhead ;;
    --v2) engine=v2 ;;
    *) echo "Usage: $0 [--v2]" >&2; exit 2 ;;
esac
cd "$(dirname "$0")/../.."
stage=$(mktemp -d "$PWD/target/check-XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
for package in atlas_science atlas_api atlas_worker; do
    archive=target/lambda/$package.zip
    test "$(stat -c %s "$archive")" -lt 52428800
    unzip -q "$archive" -d "$stage/$package"
    if [[ $package == atlas_science ]]; then continue; fi
    size=$(du -sbc "$stage/$package" "$stage/atlas_science" | tail -1 | cut -f1)
    test "$size" -lt 262144000
    cmp python/certs/rds-global-bundle.pem "$stage/$package/rds-global-bundle.pem"
done
chmod -R a+rX "$stage"
for image in python:3.12-slim public.ecr.aws/lambda/python:3.12; do
    mounts=(-v "$PWD/atlas/dist/python:/var/task:ro")
    if [[ $image == public.ecr.aws/* ]]; then
        mounts=(-v "$stage/atlas_api:/var/task:ro" -v "$stage/atlas_science:/opt:ro")
    fi
    docker run --rm --network none --user 1000:1000 --entrypoint python -i \
        -e ENGINE="$engine" -e LAMBDA_TASK_ROOT=/var/task -e PYTHONPATH=/var/task:/opt/python \
        "${mounts[@]}" "$image" - <<'PY'
from contextlib import closing
import os

from atlas.hosts import lan, mcp, hosted
from atlas.hosts.generation import Generation
os.environ.update(JWT_ISSUER="fixture",ALLOWED_CLIENT_IDS="web",API_BASE_URL="https://api.invalid",COGNITO_DOMAIN="id.invalid",SITE_ORIGIN="https://atlas.invalid")
assert hosted.handler({"httpMethod":"GET","path":"/health","headers":{}}, None)["statusCode"]==200
assert hosted.handler({"httpMethod":"GET","path":"/api/jobs","headers":{}}, None)["statusCode"]==401
assert len(mcp.TOOLS)==14
with closing(Generation(lan=False)) as gen:
    required = {"rock", "crust"}
    if os.environ["ENGINE"] == "v2":
        required.add("process")
    assert required <= {entry["id"] for entry in gen.catalogue({"method":"list"})}
print("Atlas host package OK")
PY
done
docker run --rm --network none --user 1000:1000 --entrypoint python -i \
    -e ENGINE="$engine" -e LAMBDA_TASK_ROOT=/var/task -e PYTHONPATH=/var/task:/opt/python \
    -v "$stage/atlas_worker:/var/task:ro" -v "$stage/atlas_science:/opt:ro" public.ecr.aws/lambda/python:3.12 - <<'PY'
from atlas.generation.worker import handler
import atlas_native
import os
from atlas.generation.candidates import estimate
from atlas.generation.requests import Source
assert callable(handler) and hasattr(atlas_native, "NativeDraft") == (os.environ["ENGINE"] == "v2")
assert estimate(None, Source(adaptive=1))["cells"] > 0
print("Atlas worker package OK")
PY
