#!/usr/bin/env bash
# Local developer deploy pipeline (INTEGRATION.md Step 3). CI does not call this script.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TF_DIR="${ROOT_DIR}/infrastructure/terraform"

STATE_BUCKET="${STATE_BUCKET:-tfstate-559098897826}"
STATE_REGION="${STATE_REGION:-us-east-1}"

cd "${ROOT_DIR}"

# Build Lambda artifacts (Python API and generation worker)
make build-hosts
cargo lambda build --release --bin atlas_worker

# Build SPA frontend
pnpm --dir frontend run build

# Run PostGIS schema migrations before updating API/worker Lambdas
db-migrate

# Apply Terraform infrastructure
terraform -chdir="${TF_DIR}" init -reconfigure \
  -backend-config="bucket=${STATE_BUCKET}" \
  -backend-config="region=${STATE_REGION}" \
  -backend-config="use_lockfile=true"

terraform -chdir="${TF_DIR}" apply -auto-approve
