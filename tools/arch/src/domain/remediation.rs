use std::collections::{BTreeMap, BTreeSet};

use crate::domain::manifest::Manifest;
use crate::domain::matcher::CompiledComponentMatcher;
pub use crate::domain::violation::RemediationPlaybook;
use crate::domain::violation::Violation;

struct BuiltinSpec {
    priority: u8,
    phase: &'static str,
    diagnosis: &'static str,
    recipe: &'static [&'static str],
    forbidden: &'static [&'static str],
}

pub fn build_playbooks(
    violations: &[Violation],
    manifest: &Manifest,
    matcher: &CompiledComponentMatcher,
) -> BTreeMap<String, RemediationPlaybook> {
    let mut by_rule: BTreeMap<&str, Vec<&Violation>> = BTreeMap::new();
    for v in violations {
        by_rule.entry(v.rule_id.as_str()).or_default().push(v);
    }

    let mut out = BTreeMap::new();
    for (rule_id, items) in by_rule {
        let patterns = collect_relevant_patterns(items.as_slice(), manifest, matcher);
        let playbook = if let Some(spec) = builtin_spec(rule_id) {
            RemediationPlaybook {
                rule_id: rule_id.to_string(),
                priority: spec.priority,
                phase_label: spec.phase,
                principle: items[0].principle.clone(),
                diagnosis: spec.diagnosis.to_string(),
                solid_recipe: spec.recipe.iter().map(|s| (*s).to_string()).collect(),
                forbidden_bypasses: spec.forbidden.iter().map(|s| (*s).to_string()).collect(),
                reference_patterns: patterns,
            }
        } else {
            custom_mechanism_playbook(rule_id, items[0], patterns)
        };
        out.insert(rule_id.to_string(), playbook);
    }
    out
}

fn collect_relevant_patterns(
    items: &[&Violation],
    manifest: &Manifest,
    matcher: &CompiledComponentMatcher,
) -> Vec<String> {
    let mut roles = BTreeSet::new();
    for v in items {
        if let Some(comp_id) = matcher.owner_of(&v.file)
            && let Some(comp) = manifest.components.get(comp_id)
        {
            roles.insert(comp.role.as_str());
        }
    }
    manifest
        .patterns
        .iter()
        .filter(|(_, p)| roles.contains(p.role.as_str()))
        .map(|(pid, p)| {
            format!(
                "[{pid}] {} (role '{}') — contracts: {:?}, references: {:?}",
                p.title, p.role, p.contracts, p.references
            )
        })
        .collect()
}

fn custom_mechanism_playbook(
    rule_id: &str,
    sample: &Violation,
    reference_patterns: Vec<String>,
) -> RemediationPlaybook {
    RemediationPlaybook {
        rule_id: rule_id.to_string(),
        priority: 4,
        phase_label: "Phase 4 — Domain Mechanism Integrity",
        principle: sample.principle.clone(),
        diagnosis: sample.summary.clone(),
        solid_recipe: vec![
            sample.remedy.clone(),
            "Route all callers through the sanctioned domain adapter or contract in the owning inner component.".to_string(),
        ],
        forbidden_bypasses: vec![
            "Do NOT silence this check with inline comments (`# noqa`, `# type: ignore`) or `[[exemptions]]`.".to_string(),
            "Do NOT alias or dynamically import the prohibited symbol to hide it from static AST inspection.".to_string(),
        ],
        reference_patterns,
    }
}

fn builtin_spec(rule_id: &str) -> Option<BuiltinSpec> {
    match rule_id {
        "ARCH-UNMAPPED"
        | "ARCH-MANIFEST-EMPTY"
        | "ARCH-MANIFEST-CONTRACT"
        | "ARCH-MANIFEST-PATTERN"
        | "ARCH-MANIFEST-DEP" => Some(manifest_spec()),
        "ARCH-TIER-BYPASS" => Some(tier_bypass_spec()),
        "ARCH-CYCLE-COMP" | "ARCH-CYCLE-MOD" => Some(cycle_spec()),
        "ARCH-DEP" | "ARCH-ENCAP" => Some(dep_and_encap_spec(rule_id)),
        "ARCH-OCP-TAG-SWITCH"
        | "ARCH-OCP-SWITCH"
        | "ARCH-OCP-DOWNCAST"
        | "ARCH-OCP-SELF-LOOKUP" => Some(ocp_spec(rule_id)),
        "ARCH-LSP-OVERRIDE" | "ARCH-LSP-REFUSED" | "ARCH-LSP-ARITY" | "ARCH-ISP-BLOATED"
        | "ARCH-ISP-STUB" => Some(lsp_isp_spec()),
        "ARCH-IMMUT" => Some(immut_spec()),
        "ARCH-SRP-COHESION" | "ARCH-SRP-ANEMIC" => Some(srp_spec()),
        "ARCH-QLTY-DUP" => Some(qlty_dup_spec()),
        "ARCH-LOD" => Some(lod_spec()),
        "ARCH-QLTY-NESTING" | "ARCH-QLTY-BOOL" => Some(qlty_flow_spec(rule_id)),
        "ARCH-SUPPRESS" => Some(suppress_spec()),
        _ => None,
    }
}

fn manifest_spec() -> BuiltinSpec {
    BuiltinSpec {
        priority: 1,
        phase: "Phase 1 — Manifest & Boundary Integrity",
        diagnosis: "Every production file and public contract locator must resolve cleanly in the AST so Clean Architecture and SOLID rules apply with 100% coverage.",
        recipe: &[
            "Assign unmapped files to their true architectural component (`scripts/arch component set ...`).",
            "Place files physically inside the package matching their architectural role (e.g. host entrypoints belong in `hosts/`, never inside `generation/`).",
            "Update stale `public_contracts` or `[patterns.*]` locators to live AST symbols.",
        ],
        forbidden: &[
            "Do NOT assign an inner-package file to an outer `host` or `process` role just to excuse upward imports.",
            "Do NOT delete `require_component_coverage` or `public_contracts` lists.",
        ],
    }
}

fn tier_bypass_spec() -> BuiltinSpec {
    BuiltinSpec {
        priority: 1,
        phase: "Phase 1 — Manifest & Boundary Integrity",
        diagnosis: "An inner component (e.g. Tier-1 `catalogue`) declared `may_depend_on` pointing upward to a higher Clean Architecture tier (e.g. Tier-2 `product` or `resolver`), inverting the Dependency Rule.",
        recipe: &[
            "Remove the upward `may_depend_on` entry from `architecture.toml`.",
            "Keep Tier-1 `catalogue` modules strictly limited to frozen domain facts, curves, and pure mathematical/geometric entry specifications.",
            "Move code that consumes realized `Products`, `Terrain`, or `Subject`/`Family` resolution outward into a Tier-2 (`product`) or Tier-3 (`family`) component, or invert via a narrow protocol in `foundation`/`catalogue`.",
        ],
        forbidden: &[
            "Do NOT promote a domain-value catalogue component to `product`, `family`, or `process` simply to keep mixed responsibilities in one folder.",
            "Do NOT add `may_depend_on_roles` upward edges on `[roles.*]`.",
        ],
    }
}

fn cycle_spec() -> BuiltinSpec {
    BuiltinSpec {
        priority: 1,
        phase: "Phase 1 — Manifest & Boundary Integrity",
        diagnosis: "Two or more components or runtime modules depend on each other in a cycle (violating the Acyclic Dependencies Principle), preventing independent reasoning and testing.",
        recipe: &[
            "Inspect the cycle edges with `scripts/arch graph --component <id>`.",
            "Extract shared pure value types (`@dataclass(frozen=True)`) inward into the lower-tier component so both modules depend inward on values.",
            "Where an inner mechanism needs outer policy behavior, define a narrow `Protocol` (`<= 4–6` methods) in the inner module and pass the outer implementation in (Dependency Inversion).",
        ],
        forbidden: &[
            "Do NOT hide runtime cycles behind mid-function lazy `import` statements (`PLC0415` rejects non-top-level imports).",
            "Do NOT merge distinct architectural tiers into one giant component to mask a cycle.",
        ],
    }
}

fn dep_and_encap_spec(rule_id: &str) -> BuiltinSpec {
    if rule_id == "ARCH-ENCAP" {
        BuiltinSpec {
            priority: 1,
            phase: "Phase 1 — Manifest & Boundary Integrity",
            diagnosis: "A caller reached past a component's declared `public_contracts` into an internal implementation module.",
            recipe: &[
                "Import through the target component's public facade/contract module (`scripts/arch brief <target-component>`).",
                "If a shared value type genuinely belongs to cross-component vocabulary, move that value type inward into a lower-tier contract/product module.",
            ],
            forbidden: &[
                "Do NOT blindly expose every internal solver module in `public_contracts`.",
            ],
        }
    } else {
        BuiltinSpec {
            priority: 1,
            phase: "Phase 1 — Manifest & Boundary Integrity",
            diagnosis: "An inner domain/application module imports directly from an outer or sibling delivery/storage component (violating Clean Architecture & DIP).",
            recipe: &[
                "Run `scripts/arch brief <component>` to inspect allowed outbound roles and tiers.",
                "Define a narrow domain `Protocol` in the inner component expressing only what the domain operation requires, and implement the concrete GIS/DB/HTTP adapter in the outer layer.",
                "Move orchestration glue that coordinates two outer subsystems up into the outer application/delivery composition root.",
            ],
            forbidden: &[
                "Do NOT carve out `*.adapters` subcomponents inside inner packages with `may_depend_on` exceptions to keep concrete DB/GIS imports scattered across domain files.",
                "Do NOT relabel an inner module's `role` to `host` while leaving it inside a domain package.",
            ],
        }
    }
}

fn ocp_spec(rule_id: &str) -> BuiltinSpec {
    let diag = if rule_id == "ARCH-OCP-SELF-LOOKUP" {
        "A catalogue base/entry class indexes a global registry (`BY_KEY[...]`) or variant tuple to special-case sibling entries, coupling the base abstraction to concrete variants."
    } else {
        "Behavior is dispatched procedurally by branching or indexing on string tags/discriminator keys (`if/elif`, `match`, `x.tag in CONST_SET`, or `DICT[x.tag]`) instead of polymorphic OOP objects."
    };
    BuiltinSpec {
        priority: 2,
        phase: "Phase 2 — SOLID Polymorphism (Open/Closed & Tell-Don't-Ask)",
        diagnosis: diag,
        recipe: &[
            "Model each variant axis as a frozen polymorphic class hierarchy (`@dataclass(frozen=True)`) or rich `Enum` whose variants own the behavior method directly (`variant.shape(...)`, `entry.weight(...)`).",
            "Decorate every subtype method implementation with `@override` (`from typing import override`).",
            "Move per-variant tuning constants onto named fields of the variant class itself (ADR 0028) so adding a new variant requires zero edits to caller dispatch logic.",
        ],
        forbidden: &[
            "Do NOT hoist string literals into a module `frozenset`/`tuple` (`if x.kind in TERMINAL_FORMS:`) — `ARCH-OCP-TAG-SWITCH` tracks indirect string sets.",
            "Do NOT replace `if/elif` with string-keyed callback or value dictionaries (`FABRICS[st.fabric]`, `{'a': 1.0, 'b': 2.0}[self.mode]`) — `ARCH-OCP-TAG-SWITCH` rejects string-dict tag tables.",
            "Do NOT split `if/elif` into sequential `if x.mode == 'a': ... if x.mode == 'b': ...` statements.",
        ],
    }
}

fn lsp_isp_spec() -> BuiltinSpec {
    BuiltinSpec {
        priority: 2,
        phase: "Phase 2 — SOLID Polymorphism (Liskov & Interface Segregation)",
        diagnosis: "A subtype or protocol violates behavioral substitutability (missing `@override`, strengthened parameter arity, `NotImplementedError` refused bequest, or a bloated `Protocol` forcing no-op stubs).",
        recipe: &[
            "Split wide `Protocol`s into role-specific capability protocols (`<= max_protocol_methods`, e.g. `Population` vs `Settlement`) so implementers only depend on methods they genuinely fulfill.",
            "Remove inherited methods that a concrete subtype cannot honor by factoring a narrower base abstraction rather than raising `NotImplementedError`.",
            "Keep overriding method signatures contravariant/compatible with the base contract and annotate with `@override`.",
        ],
        forbidden: &[
            "Do NOT return dummy zero/empty values or `pass` just to satisfy a bloated protocol (`ARCH-ISP-STUB`).",
        ],
    }
}

fn immut_spec() -> BuiltinSpec {
    BuiltinSpec {
        priority: 3,
        phase: "Phase 3 — Domain Immutability, Cohesion & DRY Extraction",
        diagnosis: "A type in a `frozen-types` domain role is mutable—either missing `@dataclass(frozen=True)`, inheriting mutable state, declaring `default_factory=list|dict|set`, or mutating `self.<field>.append(...)` / `self.<field>[k] = v` in place.",
        recipe: &[
            "Declare pure value types as `@dataclass(frozen=True)` (or frozen Pydantic `Contract`) using immutable `tuple[...]` and scalar/packed-array value fields.",
            "Rewrite stateful accumulator classes (e.g. procedural `*Grower` builders or mutable dict caches) as pure functions or move solver state into local variables inside a pure builder function that returns an immutable value object.",
        ],
        forbidden: &[
            "Do NOT slap `@dataclass(frozen=True)` onto a class with `field(default_factory=list|dict|set, init=False)` and mutate `self.items.append(...)` in place.",
            "Do NOT embed mutable cache dictionaries inside frozen catalogue or product records.",
        ],
    }
}

fn srp_spec() -> BuiltinSpec {
    BuiltinSpec {
        priority: 3,
        phase: "Phase 3 — Domain Immutability, Cohesion & DRY Extraction",
        diagnosis: "A class bundles multiple unrelated responsibilities—either splitting into disconnected LCOM4 field-method islands (`ARCH-SRP-COHESION`) or stuffing 10+ fields into an anemic parameter bag unpacked by procedural free functions (`ARCH-SRP-ANEMIC`).",
        recipe: &[
            "Partition the fields by which operations actually change and vary together into cohesive 3–6 field domain value objects (e.g. separating `SeedSchedule`, `LineageOrigin`, and `FrameGeometry`, or `WarpedGrid` vs `ReliefEnvelope`).",
            "Attach each operation directly as an instance method on the smaller value object whose fields it uses (Rich Domain Model / Tell-Don't-Ask).",
        ],
        forbidden: &[
            "Do NOT silence `ARCH-SRP-COHESION` by peeling methods off a bloated class into top-level `fn(bag: WideInputs)` free functions (`ARCH-SRP-ANEMIC` catches peeled parameter bags).",
            "Do NOT add dummy `self.other_field` reads inside a method to artificially bridge disconnected LCOM4 clusters.",
            "Do NOT bundle 10–15 local variables into a methodless `Bedrock`/`Base`/`Frame` scratchpad struct just to stay under Ruff's `max-args = 5`.",
        ],
    }
}

fn qlty_dup_spec() -> BuiltinSpec {
    BuiltinSpec {
        priority: 3,
        phase: "Phase 3 — Domain Immutability, Cohesion & DRY Extraction",
        diagnosis: "Qlty AST analysis detected identical or structurally isomorphic code blocks duplicated across locations—indicating missing SOLID polymorphism, Template Method structure, or cohesive value-object constructors.",
        recipe: &[
            "YOU HAVE STRUCTURAL CODE DUPLICATION — PERFORM A SOLID EXTRACTION (NOT A PROCEDURAL MACRO):",
            "If duplication is across variant functions/classes in the same domain role: extract a shared base/strategy method (**Template Method** or **Strategy Pattern**) and isolate only the variant-specific physics/formula behind `@override` hooks or named frozen variant fields.",
            "If duplication is across two different components: extract the shared domain concept inward into a lower-tier component both may legally depend on (check `scripts/arch brief <component>`), or invert via a narrow `Protocol`.",
            "If duplication is repeated multi-line value-object construction boilerplate in a catalogue: add cohesive domain defaults, `@classmethod` named constructors, or `dataclasses.replace(BASE_PROFILE, ...)` on the value object itself.",
        ],
        forbidden: &[
            "Do NOT extract a procedural helper taking 6+ positional arguments or boolean `is_variant_b: bool` mode flags (`PLR0913` / `FBT001`).",
            "Do NOT create a 10+ field anemic parameter bag to feed a shared procedural function (`ARCH-SRP-ANEMIC`).",
            "Do NOT cosmetically rename variables or reorder lines just to drop below Qlty's AST similarity mass threshold without unifying the duplicated responsibility.",
        ],
    }
}

fn lod_spec() -> BuiltinSpec {
    BuiltinSpec {
        priority: 3,
        phase: "Phase 3 — Domain Immutability, Cohesion & DRY Extraction",
        diagnosis: "Caller code reaches through multiple nested object internals (`a.b.c`), coupling callers to the transitive internal structure of collaborators (Law of Demeter violation).",
        recipe: &[
            "Add a meaningful domain query or command method on the immediate collaborator `a` (Tell-Don't-Ask, e.g. `scale.glacial_air(y)` or `route.weighted_compression(w)`) so `a` hides its internal sub-objects.",
        ],
        forbidden: &[
            "Do NOT merely split `a.b.c` across two lines via a throwaway local variable (`tmp = a.b; tmp.c`) — that hides the syntax chain without encapsulating the structural coupling.",
        ],
    }
}

fn qlty_flow_spec(rule_id: &str) -> BuiltinSpec {
    if rule_id == "ARCH-QLTY-BOOL" {
        BuiltinSpec {
            priority: 4,
            phase: "Phase 4 — Composed Control Flow & Domain Predicates",
            diagnosis: "Qlty detected a compound boolean expression with 4+ binary operators, obscuring domain intent inside caller control flow.",
            recipe: &[
                "Extract the condition into a named predicate method or `@property` on the owning domain object (e.g. `subject.is_eligible_for(...)` or `reach.crosses_seam(...)`).",
            ],
            forbidden: &[
                "Do NOT scatter raw multi-clause boolean algebra across orchestrator loops when the condition expresses a domain rule of an entity.",
            ],
        }
    } else {
        BuiltinSpec {
            priority: 4,
            phase: "Phase 4 — Composed Control Flow & Domain Predicates",
            diagnosis: "Qlty detected deeply nested control flow (`level >= 5`), indicating tangled responsibilities, missing guard clauses, or procedural branching inside loops.",
            recipe: &[
                "Flatten preconditions with early-return / `continue` **Guard Clauses**.",
                "Extract the inner loop body or branch into a focused **Composed Method** on the owning domain collaborator or polymorphic strategy.",
            ],
            forbidden: &[
                "Do NOT pass 6+ loop locals out into a disconnected procedural `_helper(...)` function—bind the extracted behavior to the cohesive domain object that owns that state.",
            ],
        }
    }
}

fn suppress_spec() -> BuiltinSpec {
    BuiltinSpec {
        priority: 4,
        phase: "Phase 4 — Domain Mechanism Integrity",
        diagnosis: "Source code contains an inline checker override (`# noqa`, `# type: ignore`, `# pyright: ignore`, `#[allow(clippy::...)]`, `@ts-ignore`).",
        recipe: &[
            "Delete the inline suppression comment and fix the underlying type, lint, or architectural defect directly.",
        ],
        forbidden: &["Agents are strictly forbidden from silencing static verifiers inline."],
    }
}
