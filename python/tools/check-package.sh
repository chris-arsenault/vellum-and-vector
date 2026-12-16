#!/usr/bin/env bash
set -euo pipefail
if [[ ${1:-} != --v2 ]]; then
    echo "Copperhead has no deployable host. Use $0 --v2 for the V2 host." >&2
    exit 2
fi
cd "$(dirname "$0")/../.."
stage=$(mktemp -d "$PWD/target/check-XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
for package in atlas_api atlas_worker; do
    archive=target/lambda/$package.zip
    test "$(stat -c %s "$archive")" -lt 52428800
    unzip -q "$archive" -d "$stage/$package"
    test "$(du -sb "$stage/$package" | cut -f1)" -lt 262144000
    cmp python/certs/rds-global-bundle.pem "$stage/$package/rds-global-bundle.pem"
done
chmod -R a+rX "$stage"
for image in python:3.12-slim public.ecr.aws/lambda/python:3.12; do
    docker run --rm --network none --user 1000:1000 --entrypoint python -i \
        -e LAMBDA_TASK_ROOT=/var/task -e PYTHONPATH=/var/task \
        -v "$stage/atlas_api:/var/task:ro" "$image" - <<'PY'
from contextlib import closing
import os

from atlas.hosts import lan, mcp, hosted
from atlas.hosts.generation import Generation
os.environ.update(JWT_ISSUER="fixture",ALLOWED_CLIENT_IDS="web",API_BASE_URL="https://api.invalid",COGNITO_DOMAIN="id.invalid",SITE_ORIGIN="https://atlas.invalid")
assert hosted.handler({"httpMethod":"GET","path":"/health","headers":{}}, None)["statusCode"]==200
assert hosted.handler({"httpMethod":"GET","path":"/api/jobs","headers":{}}, None)["statusCode"]==401
assert len(mcp.TOOLS)==14
with closing(Generation(lan=False)) as gen:
    assert {"process", "rock", "crust"} <= {entry["id"] for entry in gen.catalogue({"method":"list"})}
print("Atlas host package OK")
PY
done
docker run --rm --network none --user 1000:1000 --entrypoint python -i \
    -e LAMBDA_TASK_ROOT=/var/task -e PYTHONPATH=/var/task \
    -v "$stage/atlas_worker:/var/task:ro" public.ecr.aws/lambda/python:3.12 - <<'PY'
from atlas.generation.worker import handler
import atlas_native
assert callable(handler) and callable(atlas_native.NativeDraft.compute)
print("Atlas worker package OK")
PY
