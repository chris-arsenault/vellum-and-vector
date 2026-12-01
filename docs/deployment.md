# Deployment

## Public frontend

CI uses Ahara's shared Rust/TypeScript workflow and deploys the frontend on `main`. Its
Rust hook builds the browser artifact once after cache restoration, before the
TypeScript checks. Architecture checks run with the ordinary frontend suite.
`platform.yml` declares the `rust`, `typescript` and `terraform` stacks.

The Terraform root in `infrastructure/terraform` uses Ahara's website module to serve
`frontend/dist` at <https://maps.ahara.io> through private S3 and CloudFront, with DNS
and TLS. The built HTML supplies site metadata and explicitly selects pure browser
execution. Serve it directly: a replacement HTML shell would discard its execution-host
marker. The public frontend declares no application API, database or Cognito client.

The project registration in `ahara-infra` provisions the standard deployer role and
repository Actions secrets (`OIDC_ROLE`, `STATE_BUCKET`, `PREFIX`). Deploy that
registration before the initial product push. Later pushes to `main` use the shared CI
workflow to test, build and deploy the frontend automatically.

## LAN backend

The backend package serves the same frontend with the native service and the TrueNAS
database. Its CI/CD and Komodo setup is described in the [LAN guide](lan-backend.md).
Open <http://192.168.66.3:4123/> on the home LAN to use backend storage and computation
across devices. The backend has no public route.

Publishing user data or using a hosted presentation service requires explicit
authorization.
