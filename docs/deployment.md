# Deployment

## Hosted atlas

The shared CI workflow builds the site and server artifacts. The Python API
package at `target/lambda/atlas_api.zip` contains the typed extension, the
temporary Rust generation adapter, the RDS trust bundle and the locked runtime
dependencies. The LAN image receives the same files from `atlas/dist/python`.
The API and Step Functions worker use separate Python 3.12 packages,
`target/lambda/atlas_api.zip` and `target/lambda/atlas_worker.zip`. A stage
invocation receives the job ID and the previous published revision. Retrying
an already published stage returns the recorded progress. Terraform configures
the CloudFront site, Cognito sign-in and API behind the shared ALB. The client
reads runtime settings from `/config.js`. Map operations go to the API and
generation jobs run on Lambda through Step Functions. Published data uses PostGIS
and private S3 assets. Retained generation resources are stored separately.
Deploy through CI on main. See [ADR 0033](adr/0033-server-execution.md).

## LAN backend

The backend package serves the same frontend with the native service and the TrueNAS
database. Its CI/CD and Komodo setup is described in the [LAN guide](lan-backend.md).
Open <http://192.168.66.3:4123/> on the home LAN to use backend storage and computation
across devices. The backend has no public route.

Publishing user data or using a hosted presentation service requires explicit
authorization.
