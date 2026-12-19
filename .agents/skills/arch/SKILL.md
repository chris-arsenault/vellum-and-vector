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

- **`scripts/arch` (`make test-architecture`)** owns multi-entity structural rules and pinned `qlty 0.641.0` structural maintainability checks: component tiers & inward dependency direction (`ARCH-DEP`, `ARCH-TIER-BYPASS`), component/module acyclicity (`ARCH-CYCLE-COMP`, `ARCH-CYCLE-MOD`), public contract encapsulation (`ARCH-ENCAP`), Law of Demeter (`ARCH-LOD`), polymorphic Open/Closed dispatch vs tag switching (`ARCH-OCP-*`), Liskov substitution (`ARCH-LSP-*`), narrow protocols (`ARCH-ISP-*`), LCOM4 class cohesion & anti-bag modeling (`ARCH-SRP-COHESION`, `ARCH-SRP-ANEMIC`), transitive domain value immutability (`ARCH-IMMUT`), structural code duplication & control-flow smells (`ARCH-QLTY-DUP`, `ARCH-QLTY-NESTING`, `ARCH-QLTY-BOOL`), mechanism bans, and Arconis diagram link verification.
- **`scripts/arch check` emits an inverted, playbook-first report:** Read the `REMEDIATION EXECUTION ORDER`, `CORRECT (NON-BYPASS) REMEDIATION`, `FORBIDDEN SHORTCUTS`, and `REPO REFERENCE PATTERNS` sections at the head of each rule block before editing affected sites.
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
- **Never weaken architectural boundaries, punch upward `may_depend_on` tier exceptions (`ARCH-TIER-BYPASS`), relabel inner modules to outer roles, loosen Ruff thresholds (`max-args = 5`), or add inline suppressions** (`# noqa`, `# type: ignore`, `# pyright: ignore`, `#[allow(clippy::...)]`). `arch check` diffs `architecture.toml` against Git `HEAD` and reports role/tier promotions, boundary widenings, and new exemptions.
- **Never game AST rules with superficial syntax rewrites:**
  - Do **not** slap `@dataclass(frozen=True)` onto mutable builders/caches using `default_factory=list|dict|set` or `self.<field>.append(...)` (`ARCH-IMMUT` checks in-place collection mutations).
  - Do **not** replace string-tag `if/elif` switches with `frozenset` constants (`x.kind in TERMINAL_FORMS`) or string-keyed callback/weight dicts (`FABRICS[st.fabric]`, `{...}[self.relief]`); `ARCH-OCP-TAG-SWITCH` flags indirect set/dict string-tag dispatch. Use frozen polymorphic strategy/entry classes with `@override`.
  - Do **not** peel methods off a bloated class into procedural `fn(bag: WideRecord)` free functions or bundle 10+ local variables into an anemic parameter bag (`ARCH-SRP-ANEMIC`). Decompose into cohesive 3–6 field domain value objects owning their behavior.
  - Do **not** split `a.b.c` across two lines (`tmp = a.b; tmp.c`) to evade `ARCH-LOD`; add a Tell-Don't-Ask query/command method on `a`'s type.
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
