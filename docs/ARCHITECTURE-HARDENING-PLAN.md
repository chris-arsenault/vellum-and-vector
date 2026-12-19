# Architecture hardening plan

The working plan for what is left of the architecture cleanup. `scripts/arch check` passes.
Its accepted findings are the `[[exemptions]]` of [architecture.toml](../architecture.toml),
each with its reason. Commit `9ce01147` holds the full audit and the items since completed.

## 1. Narrow the seam between generation and map storage

The modules directly under `python/src/atlas/generation` import `atlas.gis` directly, under a
`may_depend_on` entry for `atlas.generation.adapters`. Give the sessions and drafts narrow
protocols for what they read and store, keep the PostGIS and S3 implementations at the outer
boundary, and remove the entry.

## 2. Hold the whole Python package to one lint standard

`python/pyproject.toml` limits Ruff to Copperhead and the files listed beside it.
`make ENGINE=v2 check-python` lints everything and stops at the findings in `gis`, `hosts`,
`tests` and `tools`. Fix them and drop the limit.

## Closing

Run `scripts/arch check`, `scripts/arch arconis check docs/architecture/subsystems.arconis`,
`make check-python`, `make ENGINE=v2 check-python` and `make rust-check`. Move any durable
notes into [architecture.md](architecture.md) and delete this file.
