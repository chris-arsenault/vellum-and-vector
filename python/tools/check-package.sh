#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
stage=$(mktemp -d "$PWD/target/check-XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
unzip -q target/lambda/atlas_api.zip -d "$stage"
chmod -R a+rX "$stage"
for image in python:3.12-slim public.ecr.aws/lambda/python:3.12; do
    docker run --rm --network none --user 1000:1000 --entrypoint python -i \
        -e LAMBDA_TASK_ROOT=/var/task -e PYTHONPATH=/var/task \
        -v "$stage:/var/task:ro" "$image" - <<'PY'
from contextlib import closing
import os
from pathlib import Path
from atlas.hosts import lan, mcp, hosted
from atlas.hosts.generation import Generation
os.environ.update(JWT_ISSUER="fixture",ALLOWED_CLIENT_IDS="web",API_BASE_URL="https://api.invalid",COGNITO_DOMAIN="id.invalid",SITE_ORIGIN="https://atlas.invalid")
assert hosted.handler({"httpMethod":"GET","path":"/health","headers":{}}, None)["statusCode"]==200
assert hosted.handler({"httpMethod":"GET","path":"/api/jobs","headers":{}}, None)["statusCode"]==401
assert len(mcp.TOOLS)==14
with closing(Generation(Path("/var/task/atlas_generation"),lan=False)) as gen:
    assert gen.call("defaults",{"action":"defaults"})["coasts"]
print("Atlas host package OK")
PY
done
