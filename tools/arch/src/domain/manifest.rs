use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub project: ProjectMeta,
    #[serde(default)]
    pub roles: BTreeMap<String, RoleSpec>,
    #[serde(default)]
    pub components: BTreeMap<String, ComponentSpec>,
    #[serde(default)]
    pub patterns: BTreeMap<String, PatternSpec>,
    #[serde(default)]
    pub rules: Vec<MechanismRule>,
    #[serde(default)]
    pub exemptions: Vec<Exemption>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectMeta {
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub python_roots: Vec<String>,
    #[serde(default)]
    pub scan_roots: Vec<String>,
    #[serde(default)]
    pub require_component_coverage: Vec<String>,
    #[serde(default = "default_true")]
    pub forbid_inline_suppressions: bool,
    #[serde(default = "default_true")]
    pub forbid_component_cycles: bool,
    #[serde(default = "default_true")]
    pub forbid_module_cycles: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LayerTier {
    Foundation = 0,
    DomainValue = 1,
    DomainMechanism = 2,
    DomainPolicy = 3,
    Application = 4,
    Delivery = 5,
}

impl LayerTier {
    pub fn label(self) -> &'static str {
        match self {
            Self::Foundation => "foundation (tier 0)",
            Self::DomainValue => "domain-value (tier 1)",
            Self::DomainMechanism => "domain-mechanism (tier 2)",
            Self::DomainPolicy => "domain-policy (tier 3)",
            Self::Application => "application (tier 4)",
            Self::Delivery => "delivery (tier 5)",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ImmutabilityPolicy {
    #[default]
    Unrestricted,
    FrozenTypes,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoleSpec {
    pub summary: String,
    pub tier: LayerTier,
    #[serde(default)]
    pub immutability: ImmutabilityPolicy,
    #[serde(default)]
    pub polymorphic_roots: Vec<String>,
    #[serde(default = "default_true")]
    pub require_override: bool,
    #[serde(default)]
    pub forbid_tag_switches: bool,
    #[serde(default)]
    pub max_protocol_methods: Option<usize>,
    #[serde(default)]
    pub max_stateful_lcom4: Option<usize>,
    #[serde(default)]
    pub max_chain_depth: Option<usize>,
    #[serde(default)]
    pub may_depend_on_roles: Vec<String>,
    #[serde(default)]
    pub forbid_depend_on_roles: Vec<String>,
}

impl RoleSpec {
    pub fn allows_role_dependency(&self, target_role_id: &str, target_role: &RoleSpec) -> bool {
        if self
            .forbid_depend_on_roles
            .iter()
            .any(|r| r == target_role_id)
        {
            return false;
        }
        if !self.may_depend_on_roles.is_empty() {
            return self.may_depend_on_roles.iter().any(|r| r == target_role_id);
        }
        target_role.tier <= self.tier
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComponentSpec {
    pub role: String,
    pub responsibility: String,
    pub paths: Vec<String>,
    #[serde(default)]
    pub exclude_paths: Vec<String>,
    #[serde(default)]
    pub public_contracts: Vec<String>,
    #[serde(default)]
    pub may_depend_on: Vec<String>,
    #[serde(default)]
    pub forbid_depend_on: Vec<String>,
    #[serde(default)]
    pub authorities: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatternSpec {
    pub role: String,
    pub title: String,
    pub when_to_use: String,
    #[serde(default)]
    pub contracts: Vec<String>,
    #[serde(default)]
    pub references: Vec<String>,
    #[serde(default)]
    pub guarantees: Vec<String>,
    #[serde(default)]
    pub authorities: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MechanismRule {
    pub id: String,
    pub principle: String,
    pub description: String,
    pub remedy: String,
    #[serde(default)]
    pub authority: Option<String>,
    #[serde(default)]
    pub applies_to_components: Vec<String>,
    #[serde(default)]
    pub applies_to_paths: Vec<String>,
    #[serde(default)]
    pub forbid_imports: Vec<String>,
    #[serde(default)]
    pub forbid_calls_or_attrs: Vec<String>,
    #[serde(default)]
    pub forbid_identifiers: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exemption {
    pub rule: String,
    pub target: String,
    pub reason: String,
}

impl Manifest {
    pub fn load(path: &Path) -> Result<Self> {
        let raw = std::fs::read_to_string(path)
            .with_context(|| format!("failed to read manifest at {}", path.display()))?;
        Self::from_toml_str(&raw)
            .with_context(|| format!("failed to parse manifest at {}", path.display()))
    }

    pub fn from_toml_str(raw: &str) -> Result<Self> {
        let manifest: Self = toml::from_str(raw)?;
        manifest.validate_internal()?;
        Ok(manifest)
    }

    pub fn to_toml_string(&self) -> Result<String> {
        self.validate_internal()?;
        toml::to_string_pretty(self).context("failed to serialize manifest to TOML")
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let encoded = self.to_toml_string()?;
        std::fs::write(path, encoded)
            .with_context(|| format!("failed to write manifest at {}", path.display()))
    }

    pub fn validate_internal(&self) -> Result<()> {
        for (comp_id, comp) in &self.components {
            if !self.roles.contains_key(&comp.role) {
                bail!(
                    "component '{comp_id}' references unknown role '{}'",
                    comp.role
                );
            }
            if comp.paths.is_empty() {
                bail!("component '{comp_id}' must declare at least one path glob");
            }
        }
        for (pat_id, pat) in &self.patterns {
            if !self.roles.contains_key(&pat.role) {
                bail!("pattern '{pat_id}' references unknown role '{}'", pat.role);
            }
        }
        for ex in &self.exemptions {
            if ex.reason.trim().is_empty() {
                bail!(
                    "exemption for rule '{}' on '{}' requires a non-empty architectural reason",
                    ex.rule,
                    ex.target
                );
            }
        }
        Ok(())
    }

    pub fn is_exempt(&self, rule_id: &str, file_path: &str, symbol: Option<&str>) -> bool {
        self.exemptions.iter().any(|ex| {
            ex.rule == rule_id
                && (ex.target == file_path
                    || symbol
                        .is_some_and(|s| ex.target == s || ex.target == format!("{file_path}:{s}")))
        })
    }

    pub fn diff_weakened_against(&self, baseline: &Self) -> Vec<String> {
        let mut notices = Vec::new();
        self.diff_exemptions(baseline, &mut notices);
        self.diff_roles(baseline, &mut notices);
        self.diff_components(baseline, &mut notices);
        self.diff_project_policies(baseline, &mut notices);
        notices
    }

    fn diff_exemptions(&self, baseline: &Self, notices: &mut Vec<String>) {
        for ex in &self.exemptions {
            if !baseline.exemptions.contains(ex) {
                notices.push(format!(
                    "added exemption: rule '{}' on '{}' (reason: {})",
                    ex.rule, ex.target, ex.reason
                ));
            }
        }
    }

    fn diff_roles(&self, baseline: &Self, notices: &mut Vec<String>) {
        for (role_id, role) in &self.roles {
            let Some(prev) = baseline.roles.get(role_id) else {
                continue;
            };
            if prev.immutability == ImmutabilityPolicy::FrozenTypes
                && role.immutability != ImmutabilityPolicy::FrozenTypes
            {
                notices.push(format!("weakened immutability on role '{role_id}'"));
            }
            if prev.forbid_tag_switches && !role.forbid_tag_switches {
                notices.push(format!("disabled forbid_tag_switches on role '{role_id}'"));
            }
            let prev_deps: BTreeSet<_> = prev.may_depend_on_roles.iter().collect();
            for dep in &role.may_depend_on_roles {
                if !prev_deps.contains(dep) {
                    notices.push(format!(
                        "widened role boundary: '{role_id}' now allows dependency on role '{dep}'"
                    ));
                }
            }
        }
    }

    fn diff_components(&self, baseline: &Self, notices: &mut Vec<String>) {
        for (comp_id, comp) in &self.components {
            if let Some(prev) = baseline.components.get(comp_id) {
                if let (Some(prev_r), Some(curr_r)) =
                    (baseline.roles.get(&prev.role), self.roles.get(&comp.role))
                    && curr_r.tier > prev_r.tier
                {
                    notices.push(format!(
                        "promoted component '{comp_id}' from role '{}' ({}) to outer role '{}' ({})",
                        prev.role,
                        prev_r.tier.label(),
                        comp.role,
                        curr_r.tier.label()
                    ));
                }
                diff_single_component(comp_id, prev, comp, notices);
            }
        }
    }

    fn diff_project_policies(&self, baseline: &Self, notices: &mut Vec<String>) {
        if baseline.project.forbid_inline_suppressions && !self.project.forbid_inline_suppressions {
            notices.push("disabled project.forbid_inline_suppressions".to_string());
        }
        if baseline.project.forbid_component_cycles && !self.project.forbid_component_cycles {
            notices.push("disabled project.forbid_component_cycles".to_string());
        }
        if baseline.project.forbid_module_cycles && !self.project.forbid_module_cycles {
            notices.push("disabled project.forbid_module_cycles".to_string());
        }
    }
}

fn diff_single_component(
    comp_id: &str,
    prev: &ComponentSpec,
    comp: &ComponentSpec,
    notices: &mut Vec<String>,
) {
    let prev_allowed: BTreeSet<_> = prev.may_depend_on.iter().collect();
    for dep in &comp.may_depend_on {
        if !prev_allowed.contains(dep) {
            notices.push(format!(
                "widened component boundary: '{comp_id}' now allows dependency on '{dep}'"
            ));
        }
    }
    let curr_forbid: BTreeSet<_> = comp.forbid_depend_on.iter().collect();
    for prev_ban in &prev.forbid_depend_on {
        if !curr_forbid.contains(prev_ban) {
            notices.push(format!(
                "removed forbidden dependency '{prev_ban}' from component '{comp_id}'"
            ));
        }
    }
    if !prev.public_contracts.is_empty() && comp.public_contracts.is_empty() {
        notices.push(format!(
            "removed public_contracts encapsulation list on component '{comp_id}'"
        ));
    }
}
