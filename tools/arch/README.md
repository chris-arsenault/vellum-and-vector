# `arch` — AST Architecture Manifest & SOLID OOP Verifier

`arch` is a standalone, zero-daemon Rust CLI backed by Tree-sitter (`python`, `rust`, `typescript`) that lets coding agents maintain an explicit software architecture manifest (`architecture.toml`), query pre-edit architectural briefings, enforce Clean Architecture & SOLID OOP invariants, and synchronize [Arconis](../../docs/architecture/subsystems.arconis) diagrams with live AST symbols.

## Design Boundaries

- **Agents are the sole manifest authors:** All manifest mutations go through `arch` CLI subcommands (`component`, `pattern`, `exempt`), which validate path coverage and AST symbol existence before writing `architecture.toml`. Inline checker suppressions (`# noqa`, `# type: ignore`, `# pyright: ignore`, `#[allow(clippy::...)]`, `@ts-ignore`) are banned (`ARCH-SUPPRESS`), and any manifest boundary weakening against Git `HEAD` is surfaced explicitly on `arch check`.
- **Zero overlap with native language linters:** Scalar single-function/file metrics (parameter count, function length, cyclomatic/cognitive complexity, file length, naming, formatting) belong exclusively to each language's linter (`ruff`, `clippy`, `eslint`). `arch` enforces multi-entity architectural boundaries, dependency direction, acyclicity, encapsulation, and SOLID OOP invariants that scalar linters cannot express.
- **Portable & decoupled:** `tools/arch` has its own `Cargo.toml` and `Cargo.lock` so it builds in seconds without touching host workspace lockfiles or compiled extension caches, and can be copied or installed (`cargo install --path tools/arch`) into any repository.

## CLI Reference

Invoke via `scripts/arch <subcommand>` (auto-builds the release binary on first run or source edits) or directly via `arch --root <repo>`:

```bash
# Workspace & pre-edit orientation
scripts/arch overview [--json]
scripts/arch brief <file-path-or-component-id> [--json]
scripts/arch patterns [--role <role-id>] [--json]
scripts/arch inspect <file-path-or-component-id> [--json]
scripts/arch graph [--component <component-id>] [--json]

# Verification
scripts/arch check
scripts/arch check --summary
scripts/arch check --component <component-id>
scripts/arch check --changed
scripts/arch check --json

# CLI-validated manifest authoring
scripts/arch component set <id> --role <role> --responsibility "<text>" --path "<glob>" [--public-contract <mod-or-sym>]
scripts/arch component remove <id>
scripts/arch pattern set <id> --role <role> --title "<title>" --when "<guidance>" [--contract <path:Symbol>] [--reference <path:Symbol>]
scripts/arch exempt add --rule <RULE_ID> --target <path[:Symbol]> --reason "<architectural justification>"
scripts/arch exempt list

# Arconis diagram integration
scripts/arch arconis check docs/architecture/subsystems.arconis
scripts/arch arconis emit [--layer architecture]
```

## Rule Catalogue

| Rule ID | Principle | What It Enforces |
| --- | --- | --- |
| `ARCH-CYCLE-COMP` | Clean Architecture (ADP) | Component dependency graph must be a strict DAG (Tarjan SCC). |
| `ARCH-CYCLE-MOD` | Acyclic Modules | Runtime module import graph must contain zero circular import loops. |
| `ARCH-DEP` | Clean Architecture / DIP | Dependencies must point inward along role tiers (`foundation` -> `domain-value` -> `domain-mechanism` -> `domain-policy` -> `application` -> `delivery`) and declared role/component allow-lists. |
| `ARCH-TIER-BYPASS` | Inward Tier Direction | `component.may_depend_on` may only authorize peer/inward dependencies (`target_tier <= source_tier`), never upward holes from an inner tier into an outer tier. |
| `ARCH-ENCAP` | Component Encapsulation | External callers may only import modules/symbols listed in a component's `public_contracts`. |
| `ARCH-LOD` | Law of Demeter | Cross-object attribute traversals (`a.b.c.d`, excluding `self` and imported module namespaces/constants) cannot exceed the role's `max_chain_depth`. |
| `ARCH-OCP-DOWNCAST` | SOLID — Open/Closed | Forbids `isinstance(x, ConcreteSubtype)` downcasts against subtypes of a role's `polymorphic_roots`. |
| `ARCH-OCP-SWITCH` | SOLID — Open/Closed | Harvests concrete catalogue entry keys from AST instantiations and forbids `if/elif/match` or string-set branching on those discriminator keys outside the catalogue. |
| `ARCH-OCP-TAG-SWITCH` | Polymorphism over Tag Switching | On roles with `forbid_tag_switches = true`, forbids multi-branch string-tag dispatch (`if/elif`, scalar `match`, `x.tag in MODULE_STRING_SET`, `MODULE_STRING_DICT[x.tag]`, and `{...}[x.tag]`) in favor of polymorphic objects. |
| `ARCH-OCP-SELF-LOOKUP` | Variant Independence | Forbids class methods from indexing `BY_KEY["..."]` or hardcoded variant key tuples to special-case sibling variants. |
| `ARCH-LSP-OVERRIDE` | SOLID — Liskov Substitution | Subtype methods overriding a known base/protocol method must carry explicit `@override`. |
| `ARCH-LSP-REFUSED` | SOLID — Liskov Substitution | Concrete subclasses cannot stub out an inherited concrete method with `raise NotImplementedError`. |
| `ARCH-LSP-ARITY` | SOLID — Liskov Substitution | Overriding methods cannot require more positional arguments than the base contract (strengthened preconditions). |
| `ARCH-ISP-BLOATED` | SOLID — Interface Segregation | `Protocol` / `Trait` definitions cannot exceed `max_protocol_methods`. |
| `ARCH-ISP-STUB` | SOLID — Interface Segregation | Concrete classes implementing a `Protocol` cannot stub methods with `pass` / `...` / `NotImplementedError`. |
| `ARCH-SRP-COHESION` | SOLID — Single Responsibility | Stateful mutable classes and wide (`>= 6` field) records cannot split into disconnected field-method islands (`LCOM4 > max_stateful_lcom4`). |
| `ARCH-SRP-ANEMIC` | Rich Domain Model | Forbids wide (`>= 10` field) anemic parameter bags (`<= 1` method) unpacked by `>= 2` procedural free functions in the same module. |
| `ARCH-IMMUT` | Value Immutability | Roles with `immutability = "frozen-types"` require every declared class to be genuinely, transitively immutable (forbids mutable `default_factory=list\|dict\|set` fields and in-place `self.<field>.append(...)` / `self.<field>[k] = v` mutations even on `@dataclass(frozen=True)`). |
| `ARCH-QLTY-DUP` | DRY -> SOLID Extraction | Shells out to pinned `qlty 0.641.0` (`identical-code` & `similar-code`), deduplicates clone clusters, and prescribes same-module, intra-component, or cross-component SOLID abstractions (Template Method, Strategy, or Value-Object named constructors). |
| `ARCH-QLTY-NESTING` | Composed Control Flow | Shells out to `qlty 0.641.0` (`nested-control-flow`, depth `>= 5`) and prescribes Guard Clauses + Composed Methods on owning domain objects. |
| `ARCH-QLTY-BOOL` | Domain Predicates | Shells out to `qlty 0.641.0` (`boolean-logic`) and prescribes named predicate methods (`Tell-Don't-Ask`) on the owning entity. |
| `ARCH-SUPPRESS` | Verification Integrity | Forbids inline checker suppression comments (`# noqa`, `# type: ignore`, `# pyright: ignore`, `# arch: ignore`, `#[allow(clippy::...)]`). |
| `ARCH-UNMAPPED` | Manifest Coverage | Every source file under `project.require_component_coverage` must belong to a declared component. |
| `ARCH-MANIFEST-*` | Manifest AST Integrity | Every component must match `>= 1` file, and every `public_contracts` / `patterns` symbol locator must resolve in the live AST. |

## Self-Verification

`tools/arch` dogfoods its own strict Clean Architecture manifest ([architecture.toml](./architecture.toml)):

```bash
cargo +stable test --locked --manifest-path tools/arch/Cargo.toml
cargo +stable clippy --locked --manifest-path tools/arch/Cargo.toml --all-targets -- -D warnings
scripts/arch --root tools/arch check
```
