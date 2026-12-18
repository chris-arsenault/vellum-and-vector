# Deployment

## Hosted atlas

The shared CI workflow builds the site and server artifacts. The Python API
package at `target/lambda/atlas_api.zip` contains the typed Rust extension,
the RDS trust bundle and locked runtime dependencies. The two Lambda
functions share NumPy and SciPy through the `atlas_science.zip` layer.
The LAN image receives the complete runtime from `atlas/dist/python`.
The API and Step Functions worker use the same Python 3.12 build under two names,
`target/lambda/atlas_api.zip` and `target/lambda/atlas_worker.zip`. A stage
invocation receives the job ID and the previous published revision. Retrying
an already published stage returns the recorded progress. Terraform configures
the CloudFront site, Cognito sign-in and API behind the shared ALB. The client
reads runtime settings from `/config.js`. Map operations go to the API and
generation jobs run on Lambda through Step Functions. Published data uses PostGIS
and private S3 assets. Retained generation resources are stored separately.
Pull requests run Copperhead checks. A push to main runs the checks and
deploys the Copperhead site and server through the shared CI workflow.
The manual **CI/CD** workflow on main also defaults to Copperhead.
Select `v2` there to include the comparison generator. Both builds use Copperhead for new worlds
by default. Run `make build-hosts` and `bash python/tools/check-package.sh`
to exercise the regular release locally in both runtime images. See [ADR 0033](adr/0033-server-execution.md).

## LAN backend

The backend package serves the same frontend with the Python service and the TrueNAS
database. Its CI/CD and Komodo setup is described in the [LAN guide](lan-backend.md).
Open <http://192.168.66.3:4123/> on the home LAN to use backend storage and computation
across devices. The backend has no public route.

Publishing user data or using a hosted presentation service requires explicit
authorization.
