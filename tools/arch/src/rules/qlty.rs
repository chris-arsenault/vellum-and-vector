use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;

use crate::domain::violation::Violation;
use crate::rules::contract::{EvaluationContext, RuleEvaluator};

pub struct QltyMaintainabilityRule;

impl RuleEvaluator for QltyMaintainabilityRule {
    fn evaluate(&self, ctx: &EvaluationContext<'_>, out: &mut Vec<Violation>) {
        let Some(env) = QltyExecEnv::discover(ctx.repo_root, &ctx.manifest.project.scan_roots)
        else {
            return;
        };
        let Some(findings) = env.run_smells() else {
            return;
        };
        translate_qlty_findings(ctx, &env, findings, out);
    }
}

pub fn qlty_active_for(repo_root: &Path, scan_roots: &[String]) -> bool {
    QltyExecEnv::discover(repo_root, scan_roots).is_some()
}

struct QltyExecEnv {
    binary: PathBuf,
    git_root: PathBuf,
    sub_prefix: String,
    scan_args: Vec<String>,
}

impl QltyExecEnv {
    fn discover(repo_root: &Path, scan_roots: &[String]) -> Option<Self> {
        let binary = resolve_qlty_binary()?;
        let git_root = resolve_git_toplevel(repo_root)?;
        if !git_root.join(".qlty/qlty.toml").is_file() {
            return None;
        }
        let canon_repo = repo_root
            .canonicalize()
            .unwrap_or_else(|_| repo_root.to_path_buf());
        let canon_git = git_root.canonicalize().unwrap_or(git_root);
        let rel_repo = canon_repo
            .strip_prefix(&canon_git)
            .ok()?
            .to_string_lossy()
            .replace('\\', "/");
        let sub_prefix = if rel_repo.is_empty() {
            String::new()
        } else {
            format!("{}/", rel_repo.trim_end_matches('/'))
        };

        let mut scan_args = Vec::new();
        for root in scan_roots {
            if canon_repo.join(root).exists() {
                scan_args.push(format!("{sub_prefix}{}", root.trim_start_matches("./")));
            }
        }
        if scan_args.is_empty() {
            return None;
        }
        Some(Self {
            binary,
            git_root: canon_git,
            sub_prefix,
            scan_args,
        })
    }

    fn normalize_path(&self, git_rel: &str) -> Option<String> {
        let clean = git_rel.replace('\\', "/");
        let clean = clean.trim_start_matches("./");
        if self.sub_prefix.is_empty() {
            Some(clean.to_string())
        } else {
            clean.strip_prefix(&self.sub_prefix).map(str::to_string)
        }
    }

    fn run_smells(&self) -> Option<Vec<QltyFinding>> {
        let output = Command::new(&self.binary)
            .current_dir(&self.git_root)
            .args(["smells", "--json", "--no-upgrade-check", "--quiet"])
            .args(&self.scan_args)
            .output()
            .ok()?;
        let text = String::from_utf8(output.stdout).ok()?;
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Some(Vec::new());
        }
        serde_json::from_str::<Vec<QltyFinding>>(trimmed).ok()
    }
}

fn resolve_qlty_binary() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("ARCH_QLTY_BIN") {
        let pb = PathBuf::from(p);
        if pb.is_file() {
            return Some(pb);
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let target = match std::env::consts::ARCH {
            "x86_64" => Some("x86_64-unknown-linux-gnu"),
            "aarch64" => Some("aarch64-unknown-linux-gnu"),
            _ => None,
        };
        if let Some(t) = target {
            let cached = PathBuf::from(home)
                .join(".cache/ahara/qlty-0.641.0")
                .join(format!("qlty-{t}/qlty"));
            if cached.is_file() {
                return Some(cached);
            }
        }
    }
    Command::new("qlty")
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|_| PathBuf::from("qlty"))
}

fn resolve_git_toplevel(repo_root: &Path) -> Option<PathBuf> {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let path = String::from_utf8(out.stdout).ok()?;
    let trimmed = path.trim();
    (!trimmed.is_empty()).then(|| PathBuf::from(trimmed))
}

#[derive(Debug, Deserialize)]
struct QltyFinding {
    #[serde(default)]
    driver: String,
    #[serde(rename = "ruleKey", default)]
    rule_key: String,
    #[serde(default)]
    message: String,
    #[serde(default)]
    value: Option<usize>,
    #[serde(default)]
    location: QltyLocation,
    #[serde(rename = "otherLocations", default)]
    other_locations: Vec<QltyLocation>,
    #[serde(default)]
    properties: QltyProps,
}

#[derive(Debug, Default, Deserialize)]
struct QltyLocation {
    #[serde(default)]
    path: String,
    #[serde(default)]
    range: QltyRange,
}

#[derive(Debug, Default, Deserialize)]
struct QltyRange {
    #[serde(rename = "startLine", default)]
    start_line: usize,
    #[serde(rename = "endLine", default)]
    end_line: usize,
}

#[derive(Debug, Default, Deserialize)]
struct QltyProps {
    #[serde(default)]
    structural_hash: Option<String>,
    #[serde(default)]
    mass: Option<f64>,
    #[serde(default)]
    node_kind: Option<String>,
}

fn translate_qlty_findings(
    ctx: &EvaluationContext<'_>,
    env: &QltyExecEnv,
    findings: Vec<QltyFinding>,
    out: &mut Vec<Violation>,
) {
    let mut seen_dup_hashes = BTreeSet::new();
    for f in findings {
        let Some(rel_path) = env.normalize_path(&f.location.path) else {
            continue;
        };
        if !ctx.graph.files.contains_key(&rel_path) {
            continue;
        }
        if f.driver == "duplication" {
            if let Some(h) = &f.properties.structural_hash
                && !seen_dup_hashes.insert((f.rule_key.clone(), h.clone()))
            {
                continue;
            }
            out.push(build_duplication_violation(ctx, env, &rel_path, &f));
        } else if let Some(spec) = FlowSmellSpec::for_rule_key(&f.rule_key) {
            out.push(spec.build_violation(ctx, &rel_path, &f));
        }
    }
}

fn build_duplication_violation(
    ctx: &EvaluationContext<'_>,
    env: &QltyExecEnv,
    rel_path: &str,
    f: &QltyFinding,
) -> Violation {
    let start = f.location.range.start_line.max(1);
    let end = f.location.range.end_line.max(start);
    let lines = f.value.unwrap_or(end.saturating_sub(start) + 1);
    let src_comp = ctx.matcher.owner_of(rel_path);
    let siblings: Vec<(String, usize, usize)> = f
        .other_locations
        .iter()
        .filter_map(|loc| {
            let p = env.normalize_path(&loc.path)?;
            Some((
                p,
                loc.range.start_line.max(1),
                loc.range.end_line.max(loc.range.start_line.max(1)),
            ))
        })
        .collect();

    let sibling_labels: Vec<String> = siblings
        .iter()
        .map(|(p, s, e)| format!("{p}:{s}-{e}"))
        .collect();
    let kind_label = if f.rule_key == "identical-code" {
        "Identical"
    } else {
        "Structurally isomorphic"
    };
    let extraction = classify_solid_extraction(ctx, rel_path, src_comp, &siblings, &f.properties);
    let authority = src_comp
        .and_then(|c| ctx.manifest.components.get(c))
        .and_then(|c| c.authorities.first().cloned());

    Violation {
        rule_id: "ARCH-QLTY-DUP".to_string(),
        principle: "DRY — Code Duplication Requiring SOLID Extraction".to_string(),
        file: rel_path.to_string(),
        line: start,
        subject: duplicated_subject(ctx, (rel_path, start, end), &siblings, &f.properties),
        summary: format!(
            "YOU HAVE CODE DUPLICATION ({kind_label}, {lines} lines at {rel_path}:{start}-{end} <-> {:?}) — extract a SOLID abstraction",
            sibling_labels
        ),
        explanation: format!(
            "Qlty 0.641.0 detected {} (AST node '{}', mass {:.0}). Copy-pasted structure causes parallel maintenance drift.",
            f.message,
            f.properties.node_kind.as_deref().unwrap_or("block"),
            f.properties.mass.unwrap_or(0.0)
        ),
        remedy: extraction,
        authority,
    }
}

/// What an exemption names this duplication by. Rows which all state the same kind of record
/// go by that record, so editing a row leaves them recognised. Anything else goes by its hash.
fn duplicated_subject(
    ctx: &EvaluationContext<'_>,
    (file, start, end): (&str, usize, usize),
    siblings: &[(String, usize, usize)],
    props: &QltyProps,
) -> Option<String> {
    let stated = |file: &str, start: usize, end: usize| {
        let records = &ctx.graph.files.get(file)?.stated_records;
        let record = records.iter().find(|r| r.lines == (start, end))?;
        Some(record.builds.clone())
    };
    stated(file, start, end)
        .filter(|record| {
            siblings
                .iter()
                .all(|(p, s, e)| stated(p, *s, *e).as_ref() == Some(record))
        })
        .or_else(|| props.structural_hash.clone())
}

fn classify_solid_extraction(
    ctx: &EvaluationContext<'_>,
    rel_path: &str,
    src_comp: Option<&str>,
    siblings: &[(String, usize, usize)],
    props: &QltyProps,
) -> String {
    let is_data_ctor = matches!(
        props.node_kind.as_deref(),
        Some("keyword_argument" | "call" | "tuple" | "dictionary")
    );
    if is_data_ctor {
        return "Eliminate repeated constructor boilerplate using cohesive domain value defaults, `@classmethod` named constructors, or `dataclasses.replace(BASE, ...)` on the value type itself (never positional helper macros).".to_string();
    }
    let same_file = siblings.iter().all(|(p, _, _)| p == rel_path);
    if same_file {
        return "Same-module clone: extract a **Template Method**, **Strategy**, or cohesive method on the owning domain class, isolating only the varying formula behind `@override` or a named value field.".to_string();
    }
    let other_comps: BTreeSet<&str> = siblings
        .iter()
        .filter_map(|(p, _, _)| ctx.matcher.owner_of(p))
        .filter(|c| Some(*c) != src_comp)
        .collect();
    if other_comps.is_empty() {
        format!(
            "Intra-component clone in '{}': extract a shared polymorphic base/strategy method (`@override`) or frozen collaborator value object inside this component.",
            src_comp.unwrap_or("component")
        )
    } else {
        format!(
            "Cross-component clone spanning '{}' and {:?}: extract the shared domain concept inward into a lower-tier component allowed by both (`scripts/arch brief {}`), or invert via a narrow `Protocol`.",
            src_comp.unwrap_or("unmapped"),
            other_comps,
            src_comp.unwrap_or(rel_path)
        )
    }
}

struct FlowSmellSpec {
    rule_id: &'static str,
    principle: &'static str,
    explanation: &'static str,
    remedy: &'static str,
}

impl FlowSmellSpec {
    fn for_rule_key(rule_key: &str) -> Option<Self> {
        match rule_key {
            "nested-control-flow" => Some(Self {
                rule_id: "ARCH-QLTY-NESTING",
                principle: "Clean Control Flow — Guard Clauses & Composed Method",
                explanation: "5+ levels of nested loops/conditionals obscure domain invariants and bundle traversal with decision policy.",
                remedy: "Flatten preconditions with early-return/`continue` Guard Clauses and extract the inner decision body into a Composed Method on the owning domain object or polymorphic strategy.",
            }),
            "boolean-logic" => Some(Self {
                rule_id: "ARCH-QLTY-BOOL",
                principle: "Tell-Don't-Ask — Named Domain Predicates",
                explanation: "Multi-clause inline boolean expressions scatter domain eligibility rules into caller control flow.",
                remedy: "Move the compound condition into a named predicate method or `@property` on the owning domain value object.",
            }),
            _ => None,
        }
    }

    fn build_violation(
        self,
        ctx: &EvaluationContext<'_>,
        rel_path: &str,
        f: &QltyFinding,
    ) -> Violation {
        let line = f.location.range.start_line.max(1);
        let authority = ctx
            .matcher
            .owner_of(rel_path)
            .and_then(|c| ctx.manifest.components.get(c))
            .and_then(|c| c.authorities.first().cloned());
        Violation {
            rule_id: self.rule_id.to_string(),
            principle: self.principle.to_string(),
            file: rel_path.to_string(),
            line,
            subject: Some(format!("line:{line}")),
            summary: format!("{} at {rel_path}:{line}", f.message),
            explanation: self.explanation.to_string(),
            remedy: self.remedy.to_string(),
            authority,
        }
    }
}
