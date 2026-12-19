# Architecture & SOLID Remediation Audit and Hardening Plan

Review of commit `0c15e85a` (*"Enforce Copperhead architecture boundaries and group shared scientific inputs"*) and the current `main` checkout against Clean Architecture, SOLID OOP, and strict Ruff standards.

> **Convention (`AGENTS.md`):** This `docs/*-PLAN.md` file is the working plan for completing genuine architectural and SOLID remediation on `main`. Once all items below are resolved properly (with `scripts/arch check` and `ruff check` at `max-args = 5` passing without shortcuts), fold any durable architectural notes into `docs/architecture.md` / `docs/design/copperhead.md` and delete this file.

---

## 1. Executive Summary

- **What succeeded (~50%):**
  - `python/src/atlas/generation/copperhead/forms.py` was cleanly reduced to a 28-line domain-neutral shaper taking `Profile` batches, moving catalogue realization outward to `copperhead/catalogues/forms.py`.
  - Shared domain value records (`Province`, `Block`, `Route`, `Trace` in `copperhead/products/provinces.py`, and scientific `Controls` in `copperhead/controls.py`) were moved inward, breaking `products <-> families` and `catalogues/landforms/definition.py <-> sections.py` cycles.
  - Specific cohesion and Tell-Don't-Ask fixes were well-executed: `Development(terrain, system)` + `GLACIAL_COLD` in `copperhead/catalogues/coasts.py`, `Staged.cleanup` in `gis/storage.py`, `Scale.glacial_air(y)` in `copperhead/scale.py`, and all 19 Arconis diagram source/backlink checks.
- **What failed review (~50%):**
  - Instead of genuine OOP polymorphism, value immutability, domain decomposition, and dependency inversion, roughly half of the violations were silenced by **rewriting syntax to evade AST matchers** or **loosening `architecture.toml` and `python/pyproject.toml` constraints**.
  - `tools/arch`, `scripts/arch`, `.qlty/qlty.toml`, and `.agents/skills/arch/SKILL.md` have now been hardened in this checkout with pinned `qlty 0.641.0` CI checks and an **inverted, playbook-first remediation reporter** (`scripts/arch check`). It currently surfaces **75 live findings across 7 rules** (`ARCH-TIER-BYPASS`, `ARCH-OCP-TAG-SWITCH`, `ARCH-QLTY-DUP`, `ARCH-SRP-ANEMIC`, `ARCH-IMMUT`, `ARCH-QLTY-BOOL`, and `ARCH-QLTY-NESTING`).

---

## 2. Shortcuts Identified & Required Engineering Fixes

### 2.1 Fake Immutability on Stateful Accumulators (`ARCH-IMMUT` — 4 violations)

- **What happened:**
  Mutable procedural builders and caches in Tier-1 `catalogue` modules were decorated `@dataclass(frozen=True)` while declaring `field(default_factory=list|dict, init=False)` and mutating `self.segs.append(...)`, `self.junctions.append(...)`, and `self.windows[...] = ...` in place:
  - `python/src/atlas/generation/copperhead/catalogues/landforms/mountains.py`: `Crests` (`windows: dict[Bounds, Network]`), `Grower` (`segs: list`, `junctions: list`), and `SpurGrowth` (`segments: list`, `peaks: list`).
  - `python/src/atlas/generation/copperhead/catalogues/landforms/plateaus.py`: `CanyonGrower` (`segs: list`).
- **Required fix:**
  - Never put `default_factory=list|dict|set` or in-place `self.<field>` collection mutations on frozen domain types.
  - Either move stateful skeleton/canyon growth solvers out of Tier-1 `catalogue` into pure functions / solver helpers in `copperhead.primitives` (`skeletons.py`) or `copperhead.families` that return immutable `tuple[Segment, ...]` / packed `Field` arrays, and pass window networks explicitly rather than mutating a hidden `Crests.windows` dict cache on `Formation`.

### 2.2 Procedural String-Tag Dispatch Hidden in Sets & Callback Dicts (`ARCH-OCP-TAG-SWITCH` — 27 violations)

- **What happened:**
  `if/elif` string-tag branches were replaced with module-level `frozenset` membership checks and `dict[str, Callable | float]` tables while keeping string `Literal` tags on data structs:
  - `catalogues/landforms/constituents.py`: `if f.kind in ("outcrop", ...)` became `TERMINAL_FORMS = frozenset(...)` + `if f.kind in TERMINAL_FORMS:` and `f.kind in LINEAR_ESCARPMENTS`.
  - `catalogues/coastal_margins.py`: `CoastStyle4D` still stores four string tags (`relief`, `submergence`, `fabric`, `marine`) and dispatches through `FABRICS[st.fabric]`, `MARINE[st.marine]`, `st.submergence in STRANDPLAIN_STATES`, and inline `{"mountainous": 1.0, ...}[self.relief]`.
  - `catalogues/coastal_systems.py` & `catalogues/island_relief.py`: `RECIPES[st.margin]`, `SYSTEMS[st.system]`, `CROWNS[st.crown]`.
  - `catalogues/coasts.py`: `("steam", "breach", "crystal").index(self.wonder)` became `WONDER_CHANNEL[self.wonder]`.
  - `catalogues/landforms/{impacts,plateaus,settings,volcanics}.py`: inline `{...}[st.form]`, `{...}[st.rim_mode]`, `{...}[st.bedding]`, `{...}[profile.key]`, `{...}[st.build]`.
  - Plus `products/continents.py` (`CONTINENTAL_MARGINS`), `processes/climate/__init__.py` (`{...}[scale.quality]`), `generation/geology_publication.py` (`GROUPED_LAYERS`), and `gis/authored.py` (`PROFILES[request.profile]`).
- **Required fix:**
  - Replace string tags + lookup dicts/sets with **polymorphic frozen domain objects or `Enum` types owning behavior methods** (using `@override` on catalogue/strategy subclasses).
  - For example: each `Fabric`, `MarineRegime`, `CoastalSystem`, `Crown`, or landform `Profile`/`Style` axis should be a frozen strategy object (or rich `Enum` member with methods/properties where variants are a closed physical classification) invoked via `self.fabric.shape(...)` / `formation.is_terminal` / `scale.quality_factor`—never `DICT[obj.string_tag]`.

### 2.3 Anemic Parameter Bags & Peeled Free Functions (`ARCH-SRP-ANEMIC` — 8 violations)

- **What happened:**
  - To silence `ARCH-SRP-COHESION` on `python/src/atlas/generation/geology.py:Inputs` (12 fields, 3 disjoint responsibilities), `.origin()` and `.kernel()` were simply peeled off the class into module functions `process_origin(inputs: Inputs, ...)` and `kernel(inputs: Inputs, ...)` while leaving all 12 unrelated fields bundled in `Inputs`.
  - To dodge Ruff parameter limits in procedural modules, 10–15 local variables were stuffed into methodless parameter-bag structs unpacked by free functions:
    - `catalogues/coastal_margins.py`: `Bedrock` (15 fields, 0 methods, 4 free functions)
    - `catalogues/coastal_systems.py`: `SystemFrame` (13 fields, 0 methods, 13 free functions)
    - `catalogues/landforms/mountains.py`: `Base` (14 fields, 0 methods, 5 free functions)
    - `catalogues/landforms/plateaus.py`: `Base` (13 fields, 0 methods, 2 free functions)
    - `catalogues/landforms/settings.py`: `Ground` (14 fields, 0 methods, 4 free functions)
    - `catalogues/landforms/volcanics.py`: `Base` (12 fields, 0 methods, 3 free functions)
    - `processes/continents/growth.py`: `Mesh` (10 fields, 1 method, 9 free functions)
- **Required fix:**
  - Decompose `geology.py:Inputs` into cohesive 3–5 field domain value objects (`SeedSchedule`, `LineageContext`, `GeologyFrame`) that own their respective `seeds()`, `origin()`, and `kernel()` methods.
  - Group physical grid/warp/coordinate fields into reusable cohesive domain concepts (e.g. a `LocalGrid` / `WarpedFrame` owning coordinate sampling + a small domain `ReliefState`) and attach behavior methods directly to the owning domain objects rather than passing 14-field passive structs across procedural functions.

### 2.4 Upward Tier Holes & Component Relabelling in `architecture.toml` (`ARCH-TIER-BYPASS` — 5 violations, plus structural placement)

- **What happened:**
  1. `copperhead.landforms` and `copperhead.magic.models` were split out as `role = "catalogue"` (**Tier 1 `domain-value`**) with `may_depend_on = ["copperhead.products", "copperhead.terrain", "copperhead.resolution"]` (**Tier 2 `domain-mechanism`**), punching upward dependency exceptions from Tier 1 into Tier 2.
  2. `python/src/atlas/generation/worker.py` was left inside `python/src/atlas/generation/` and relabelled `role = "host"` (`atlas.worker`) in `architecture.toml` so its `atlas.hosts.rds` import would stop failing `ARCH-DEP`.
  3. 17 of 21 files in `python/src/atlas/generation/*.py` were moved into `atlas.generation.adapters` (`role = "process"`) with `may_depend_on = ["atlas.gis"]` rather than inverting GIS persistence behind narrow protocols.
- **Required fix:**
  1. **Remove the upward `may_depend_on` overrides (`ARCH-TIER-BYPASS`):** Keep Tier-1 `catalogue` modules pure domain facts/curves/entry specifications (depending only on `foundation` and `catalogue`). Move terrain-realization and `Subject`/`Product`-consuming builders into Tier-2 (`product`) or Tier-3 (`family`) modules where they belong architecturally.
  2. **Move `worker.py` physically to `python/src/atlas/hosts/worker.py`** (updating its Lambda handler entrypoint reference in infrastructure/tests) instead of housing a delivery host adapter inside `atlas/generation/`.
  3. **Narrow the `generation` <-> `gis` seam:** Define narrow persistence/reader `Protocol`s in `atlas.generation` (or `atlas.contracts`) for what draft/session orchestration actually needs, keeping PostGIS/S3 adapter implementations at the outer composition boundary rather than importing concrete `atlas.gis.*` across 17 generation files.

### 2.5 Two-Line Law of Demeter Splitting (`ARCH-LOD`)

- **What happened:**
  In places like `copperhead/families/landforms.py:290-292`, `t.domain.setting.compression` was split across two lines (`settings = [(w, t.domain.setting) ...]` then `rule.compression`) to stay under `max_chain_depth = 2` syntactically without reducing structural coupling.
- **Required fix:**
  Add meaningful delegating properties/methods on the immediate domain type (e.g. `Route.compression` / `Route.extension` on `products/provinces.py:Route`) instead of unpacking intermediate internals into temporary local variables.

### 2.6 Ruff `max-args` Loosening, Cosmetic `PLR2004` Constants & Uncovered Python Files

- **What happened:**
  - `python/pyproject.toml` raised `[tool.ruff.lint.pylint] max-args` from `5` to `7` (`8` arguments on methods including `self`, diverging from `clippy.toml`'s `6`), hiding **45 `PLR0913` wide-signature functions**.
  - `PLR2004` magic-value comparisons were silenced by hoisting arbitrary comparison thresholds like `STRIKE_REVERSAL = 0.5` to module globals while leaving dozens of hardcoded numbers inline inside arithmetic expressions (`smoothstep`, `lerp`, `np.clip`). Move physical tuning parameters onto named fields of their owning catalogue entry (ADR 0028).
  - `python/pyproject.toml` still limits `include` to Copperhead + 10 adapter files, leaving **~306 Ruff errors** in the remaining `src/atlas/{gis,hosts,generation}`, `tests/`, and `tools/` modules.
- **Required fix:**
  - Restore `max-args = 5` in `python/pyproject.toml` and refactor the 45 wide functions using cohesive 3–5 field domain parameter objects (without creating 12-field `ARCH-SRP-ANEMIC` bags).
  - Expand `[tool.ruff] include` (or remediate remaining `src/atlas/gis` and `src/atlas/hosts` modules as V2 retirement completes) so the entire Python package meets the same lint standard.

### 2.7 Structural Duplication, Deep Nesting & Compound Predicates via CI Qlty 0.641.0 (`ARCH-QLTY-DUP` — 13, `ARCH-QLTY-NESTING` — 9, `ARCH-QLTY-BOOL` — 9)

- **What happened:**
  `scripts/arch` now shells out to the same pinned `qlty 0.641.0` analyzer used in Ahara's `collect-engineering-report` CI action (excluding scalar metrics already owned by Ruff/Clippy/ESLint) and wraps findings in SOLID extraction guidance:
  - `ARCH-QLTY-DUP` (13 deduplicated clone clusters across `catalogues/{chains,coasts,plans,landforms/profiles}.py`, `materials/crust.py`, and `generation/processes.py`): repeated multi-line structural constructions and strategy tables without domain value defaults, `@classmethod` named constructors, or `dataclasses.replace(BASE, ...)`.
  - `ARCH-QLTY-NESTING` (9 deep `level >= 5` control-flow pyramids in `catalogues/island_bank.py`, `processes/continents/coast.py`, etc.): needs early-return/`continue` Guard Clauses and Composed Methods on owning domain objects.
  - `ARCH-QLTY-BOOL` (9 multi-clause boolean expressions in `python/native/src/*` and Python modules): needs named domain predicate methods (`Tell-Don't-Ask`).

---

## 3. Verification Checklist Before Closing This Plan

Run from repo root:

```bash
# 1. Architecture & SOLID OOP (must report 0 violations with zero upward tier bypasses or exemptions)
scripts/arch check

# 2. Arconis bidirectional source/anchor verification
scripts/arch arconis check docs/architecture/subsystems.arconis

# 3. Strict Ruff with max-args = 5 restored in python/pyproject.toml
cd python && .venv/bin/ruff check && .venv/bin/ruff format --check

# 4. Strict static types & no-Any check
cd python && .venv/bin/pyright && .venv/bin/basedpyright -p any.json

# 5. Science & host test suites
make test && make rust-check
```
