use crate::domain::code_graph::{CodeGraph, FileUnit, TypeDef, TypeKind};
use crate::domain::manifest::{ComponentSpec, ImmutabilityPolicy, RoleSpec};
use crate::domain::violation::Violation;
use crate::rules::contract::{EvaluationContext, RuleEvaluator};

pub struct SrpAndImmutabilityRule;

impl RuleEvaluator for SrpAndImmutabilityRule {
    fn evaluate(&self, ctx: &EvaluationContext<'_>, out: &mut Vec<Violation>) {
        for (rel_path, unit) in &ctx.graph.files {
            let Some(comp_id) = ctx.matcher.owner_of(rel_path) else {
                continue;
            };
            let Some(comp) = ctx.manifest.components.get(comp_id) else {
                continue;
            };
            let Some(role) = ctx.manifest.roles.get(&comp.role) else {
                continue;
            };
            let owner = OwnerCtx {
                unit,
                comp_id,
                comp,
                role,
            };
            for ty in &unit.types {
                check_type_immutability(ctx, &owner, ty, out);
                check_type_cohesion(ctx, &owner, ty, out);
            }
        }
    }
}

struct OwnerCtx<'a> {
    unit: &'a FileUnit,
    comp_id: &'a str,
    comp: &'a ComponentSpec,
    role: &'a RoleSpec,
}

fn check_type_immutability(
    ctx: &EvaluationContext<'_>,
    owner: &OwnerCtx<'_>,
    ty: &TypeDef,
    out: &mut Vec<Violation>,
) {
    if owner.role.immutability == ImmutabilityPolicy::FrozenTypes
        && !ctx.graph.is_transitively_frozen(owner.unit, ty)
    {
        out.push(Violation {
            rule_id: "ARCH-IMMUT".to_string(),
            principle: "Value Immutability / Clean Domain State".to_string(),
            file: owner.unit.rel_path.clone(),
            line: ty.line,
            subject: Some(ty.name.clone()),
            summary: format!(
                "Type '{}' in component '{}' (role '{}') must be immutable",
                ty.name, owner.comp_id, owner.comp.role
            ),
            explanation: format!(
                "Role '{}' enforces frozen domain types ({}) so geographic state and catalogue facts cannot be silently mutated across consumers.",
                owner.comp.role, owner.role.summary
            ),
            remedy: "Use `@dataclass(frozen=True)` (or inherit from a frozen base without mutable state) and return new values instead of mutating `self`.".to_string(),
            authority: owner.comp.authorities.first().cloned(),
        });
    }
}

fn check_type_cohesion(
    ctx: &EvaluationContext<'_>,
    owner: &OwnerCtx<'_>,
    ty: &TypeDef,
    out: &mut Vec<Violation>,
) {
    let Some(max_lcom4) = owner.role.max_stateful_lcom4 else {
        return;
    };
    if matches!(
        ty.kind,
        TypeKind::Protocol | TypeKind::Trait | TypeKind::Enum
    ) {
        return;
    }
    let is_frozen = ctx.graph.is_transitively_frozen(owner.unit, ty);
    if is_frozen && ty.declared_fields.len() < 6 {
        return;
    }
    let clusters = CodeGraph::stateful_lcom4(ty);
    if clusters.len() > max_lcom4 {
        out.push(Violation {
            rule_id: "ARCH-SRP-COHESION".to_string(),
            principle: "SOLID — Single Responsibility (LCOM4 Cohesion)".to_string(),
            file: owner.unit.rel_path.clone(),
            line: ty.line,
            subject: Some(ty.name.clone()),
            summary: format!(
                "Class '{}' splits into {} disconnected field-method clusters (max_stateful_lcom4 = {max_lcom4})",
                ty.name,
                clusters.len()
            ),
            explanation: format!(
                "Instance methods partition into non-overlapping field groups: {:?}. Disjoint state islands indicate multiple responsibilities bundled into one class.",
                clusters
            ),
            remedy: "Extract each independent state cluster into its own focused value object or collaborator class.".to_string(),
            authority: owner.comp.authorities.first().cloned(),
        });
    }
}
