# Architecture hardening plan

The working plan for what is left of the architecture cleanup. `scripts/arch check` passes.
Its accepted findings are the `[[exemptions]]` of [architecture.toml](../architecture.toml),
each with its reason. Commit `9ce01147` holds the full audit and the items since completed.

## 1. Hold the whole Python package to one lint standard

`python/pyproject.toml` limits Ruff to Copperhead and the files listed beside it.
`make ENGINE=v2 check-python` lints everything and stops at the findings in `gis`, `hosts`,
`tests` and `tools`. Fix them and drop the limit.

## Closing

Run `scripts/arch check`, `scripts/arch arconis check docs/architecture/subsystems.arconis`,
`make check-python`, `make ENGINE=v2 check-python` and `make rust-check`. Move any durable
notes into [architecture.md](architecture.md) and delete this file.
