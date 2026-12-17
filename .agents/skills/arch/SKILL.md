---
name: arch
description: >-
  Query, verify, and maintain the project's software architecture manifest (`architecture.toml`),
  Clean Architecture boundaries, SOLID OOP invariants, and Arconis diagram links using `scripts/arch`.
  Activate before adding or refactoring modules, investigating architectural or SOLID violations,
  registering new components or extension patterns, or syncing Arconis diagrams.
---

# Architecture Manifest & SOLID OOP Workflow (`arch`)

`scripts/arch` is an AST-driven architecture and SOLID OOP verifier backed by [architecture.toml](../../../architecture.toml) (CLI reference and rule catalogue in [tools/arch/README.md](../../../tools/arch/README.md)).

## Responsibility Split with Language Linters

- **`scripts/arch` (`make test-architecture`)** owns multi-entity structural rules: component tiers & inward dependency direction (`ARCH-DEP`), component/module acyclicity (`ARCH-CYCLE-COMP`, `ARCH-CYCLE-MOD`), public contract encapsulation (`ARCH-ENCAP`), Law of Demeter (`ARCH-LOD`), polymorphic Open/Closed dispatch vs tag switching (`ARCH-OCP-*`), Liskov substitution (`ARCH-LSP-*`), narrow protocols (`ARCH-ISP-*`), LCOM4 class cohesion (`ARCH-SRP-COHESION`), transitive domain value immutability (`ARCH-IMMUT`), mechanism bans, and Arconis diagram link verification.
- **Language linters (`make lint-python` / Ruff, Clippy, ESLint)** own scalar code metrics: cyclomatic/cognitive complexity, parameter count, function/file length, naming, unused arguments, and formatting.
- **Run both without fail-fast short-circuiting:** `make -k lint` (or `scripts/arch check` and `make lint-python` separately).

## Pre-Edit Procedure

1. **Brief before editing:** Before modifying a module or adding a feature, run:
   ```bash
   scripts/arch brief <path-or-component-id>
   ```
   Read its Clean Architecture tier, allowed outbound dependencies, `public_contracts`, OOP invariants (`immutability`, `polymorphic_roots`, `require_override`), and approved extension patterns.
2. **Inspect types and edges when refactoring:**
   ```bash
   scripts/arch inspect <path-or-component-id>
   scripts/arch graph --component <component-id>
   ```
3. **Verify incrementally:**
   ```bash
   scripts/arch check --changed
   scripts/arch check --component <component-id>
   ```

## Manifest Maintenance Rules (Agent-Only Authoring)

- Agents maintain `architecture.toml` through `scripts/arch` mutators (`component set`, `pattern set`, `exempt add`), which validate file globs and AST symbol locators before saving.
- **Never weaken architectural boundaries or add inline suppressions** (`# noqa`, `# type: ignore`, `# pyright: ignore`, `#[allow(clippy::...)]`) to silence a failure. `arch check` diffs `architecture.toml` against Git `HEAD` and reports boundary widenings and new exemptions.
- When adding a new package or module under `python/src/atlas/` (`ARCH-UNMAPPED`), assign it to the appropriate component or register a new component:
  ```bash
  scripts/arch component set <component.id> \
    --role <foundation|catalogue|resolver|product|family|process|gis|host> \
    --responsibility "<single clear responsibility>" \
    --path "<repo-relative-glob>"
  ```

## Playbook for Remediating Existing Violations

When cleaning up architectural and SOLID debt across a branch:

1. **Check coverage & manifest health first:**
   Run `scripts/arch check --summary`. Fix any `ARCH-UNMAPPED` or `ARCH-MANIFEST-*` items first so every production file is assigned to its true architectural role.
2. **Break cycles and DIP inversions from inner tiers outward (`ARCH-CYCLE-*`, `ARCH-DEP`, `ARCH-ENCAP`):**
   Work from `foundation` (tier 0) -> `catalogue` (tier 1) -> `resolver`/`product` (tier 2) -> `family` (tier 3) -> `process`/`gis` (tier 4) -> `host` (tier 5). Extract shared value records inward or introduce a narrow `Protocol` (`<= max_protocol_methods`) in the inner component instead of importing outer policies, processes, GIS, or hosts.
3. **Replace procedural tag switches with frozen polymorphism (`ARCH-OCP-*`, `ARCH-IMMUT`):**
   Convert string-tag switches (`if/elif/match` on `.kind`, `.fabric`, `.marine`, `.system`, `.command`) and sibling `BY_KEY["..."]` self-lookups into `@dataclass(frozen=True)` subclasses overriding behavior methods with `@override`.
4. **Resolve cohesion splits and Demeter chains (`ARCH-SRP-COHESION`, `ARCH-LOD`):**
   Split classes with `LCOM4 > 1` into focused value objects/collaborators per state cluster, and replace multi-hop `a.b.c` traversals with Tell-Don't-Ask methods on the immediate collaborator.
5. **Clear scalar lint and Arconis checks:**
   Run `make lint-python` (`cd python && .venv/bin/ruff check`) and `scripts/arch arconis check docs/architecture/subsystems.arconis`.
