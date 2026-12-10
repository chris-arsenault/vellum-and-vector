#!/usr/bin/env bash
# Local developer deploy pipeline (INTEGRATION.md Step 3). CI does not call this script.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TF_DIR="${ROOT_DIR}/infrastructure/terraform"

STATE_BUCKET="${STATE_BUCKET:-tfstate-559098897826}"
STATE_REGION="${STATE_REGION:-us-east-1}"

cd "${ROOT_DIR}"

# Build native Lambda artifacts (API + generation worker)
CARGO_TARGET_DIR=target-lambda cargo lambda build --release --bin atlas_api --bin atlas_worker
mkdir -p target
ln -sfn "$(pwd)/target-lambda/lambda" target/lambda

# Build WASM browser engine and SPA frontend
make wasm-engine
pnpm --dir frontend run build

# Run PostGIS schema migrations before updating API/worker Lambdas
db-migrate

# Apply Terraform infrastructure
terraform -chdir="${TF_DIR}" init -reconfigure \
  -backend-config="bucket=${STATE_BUCKET}" \
  -backend-config="region=${STATE_REGION}" \
  -backend-config="use_lockfile=true"

terraform -chdir="${TF_DIR}" apply -auto-approve
