use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};

use crate::arconis::{check_arconis_diagram, emit_arconis_layer};
use crate::ast::WorkspaceScanner;
use crate::cli::args::{ArconisCommands, ComponentCommands, ExemptCommands, PatternCommands};
use crate::domain::manifest::{ComponentSpec, Exemption, Manifest, PatternSpec};
use crate::domain::matcher::CompiledComponentMatcher;
use crate::domain::violation::{CheckReport, Violation};
use crate::rules::{ArchitectureEngine, CheckFilter};

pub struct CheckArgs<'a> {
    pub component: Option<&'a str>,
    pub changed_only: bool,
    pub summary_only: bool,
    pub as_json: bool,
}

pub fn cmd_check(
    repo_root: &Path,
    manifest_path: &Path,
    manifest: &Manifest,
    args: CheckArgs<'_>,
) -> Result<i32> {
    let scanner = WorkspaceScanner::from_manifest(manifest);
    let graph = scanner.scan(repo_root, manifest)?;
    let changed_set = if args.changed_only {
        Some(git_changed_files(repo_root)?)
    } else {
        None
    };

    let engine = ArchitectureEngine::new();
    let report = engine.check(
        repo_root,
        manifest_path,
        manifest,
        &graph,
        CheckFilter {
            component: args.component,
            files: changed_set.as_ref(),
        },
    )?;

    if args.as_json {
        let _ = writeln!(
            std::io::stdout(),
            "{}",
            serde_json::to_string_pretty(&report)?
        );
        return Ok(if report.is_clean() { 0 } else { 1 });
    }

    let matcher = CompiledComponentMatcher::compile(manifest)?;
    render_check_report(&report, &matcher, args.summary_only);
    Ok(if report.is_clean() { 0 } else { 1 })
}

fn render_check_report(
    report: &CheckReport,
    matcher: &CompiledComponentMatcher,
    summary_only: bool,
) {
    let mut out = std::io::stdout();
    if !report.manifest_notices.is_empty() {
        let _ = writeln!(out, "MANIFEST BOUNDARY DRIFT vs HEAD:");
        for notice in &report.manifest_notices {
            let _ = writeln!(out, "  ! {notice}");
        }
        let _ = writeln!(out);
    }

    if report.is_clean() {
        let _ = writeln!(
            out,
            "arch check: OK ({} files, {} AST types, {} import edges verified)",
            report.scanned_files, report.scanned_types, report.evaluated_edges
        );
        return;
    }

    if !summary_only {
        for v in &report.violations {
            print_single_violation(&mut out, v);
        }
    }
    print_violation_scoreboard(&mut out, report, matcher);
    eprintln!(
        "arch check: FAILED with {} architectural and SOLID violation(s)",
        report.violations.len()
    );
}

fn print_single_violation(out: &mut dyn Write, v: &Violation) {
    let _ = writeln!(out, "{} [{}]", v.rule_id, v.principle);
    let _ = writeln!(out, "  Location: {}:{}", v.file, v.line);
    let _ = writeln!(out, "  Summary:  {}", v.summary);
    let _ = writeln!(out, "  Why:      {}", v.explanation);
    let _ = writeln!(out, "  Remedy:   {}", v.remedy);
    if let Some(auth) = &v.authority {
        let _ = writeln!(out, "  Authority: {auth}");
    }
    let _ = writeln!(out);
}

fn print_violation_scoreboard(
    out: &mut dyn Write,
    report: &CheckReport,
    matcher: &CompiledComponentMatcher,
) {
    let mut by_rule: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    let mut by_comp: BTreeMap<String, usize> = BTreeMap::new();
    for v in &report.violations {
        *by_rule
            .entry((v.rule_id.as_str(), v.principle.as_str()))
            .or_default() += 1;
        let owner = matcher
            .owner_of(&v.file)
            .unwrap_or("(unmapped/manifest)")
            .to_string();
        *by_comp.entry(owner).or_default() += 1;
    }

    let mut rule_rows: Vec<_> = by_rule.into_iter().collect();
    rule_rows.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.0.cmp(b.0.0)));
    let mut comp_rows: Vec<_> = by_comp.into_iter().collect();
    comp_rows.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));

    let _ = writeln!(
        out,
        "=== ARCHITECTURE & SOLID VIOLATION SUMMARY ({} files, {} types, {} edges) ===",
        report.scanned_files, report.scanned_types, report.evaluated_edges
    );
    let _ = writeln!(out, "\nBy Rule / Principle:");
    for ((rule_id, principle), count) in rule_rows {
        let _ = writeln!(out, "  {:>4}  {:<24} {}", count, rule_id, principle);
    }
    let _ = writeln!(out, "\nBy Component:");
    for (comp, count) in comp_rows {
        let _ = writeln!(out, "  {:>4}  {}", count, comp);
    }
    let _ = writeln!(out);
}

fn git_changed_files(repo_root: &Path) -> Result<BTreeSet<String>> {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .args(["status", "--porcelain"])
        .output()
        .context("failed to invoke git status --porcelain")?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut paths = BTreeSet::new();
    for line in text.lines() {
        if line.len() > 3 {
            let entry = line[3..].trim();
            let actual = entry.rsplit(" -> ").next().unwrap_or(entry);
            paths.insert(actual.to_string());
        }
    }
    Ok(paths)
}

pub fn cmd_component(
    repo_root: &Path,
    manifest_path: &Path,
    manifest: &mut Manifest,
    action: ComponentCommands,
) -> Result<i32> {
    match action {
        ComponentCommands::Set {
            id,
            role,
            responsibility,
            paths,
            exclude_paths,
            public_contracts,
            may_depend_on,
            forbid_depend_on,
            authorities,
        } => {
            manifest.components.insert(
                id.clone(),
                ComponentSpec {
                    role,
                    responsibility,
                    paths,
                    exclude_paths,
                    public_contracts,
                    may_depend_on,
                    forbid_depend_on,
                    authorities,
                },
            );
            verify_and_save_component(repo_root, manifest_path, manifest, &id)
        }
        ComponentCommands::Remove { id } => {
            if manifest.components.remove(&id).is_none() {
                bail!("component '{id}' does not exist in manifest");
            }
            manifest.save(manifest_path)?;
            println!("Removed component '{id}' from {}", manifest_path.display());
            Ok(0)
        }
    }
}

fn verify_and_save_component(
    repo_root: &Path,
    manifest_path: &Path,
    manifest: &Manifest,
    id: &str,
) -> Result<i32> {
    manifest.validate_internal()?;
    let scanner = WorkspaceScanner::from_manifest(manifest);
    let graph = scanner.scan(repo_root, manifest)?;
    let matcher = CompiledComponentMatcher::compile(manifest)?;
    let matched = graph
        .files
        .keys()
        .filter(|p| matcher.owner_of(p) == Some(id))
        .count();
    if matched == 0 {
        bail!("refusing to save component '{id}': path globs matched 0 source files");
    }
    manifest.save(manifest_path)?;
    println!(
        "Saved component '{id}' ({matched} matched files) in {}",
        manifest_path.display()
    );
    Ok(0)
}

pub fn cmd_pattern(
    repo_root: &Path,
    manifest_path: &Path,
    manifest: &mut Manifest,
    action: PatternCommands,
) -> Result<i32> {
    match action {
        PatternCommands::Set {
            id,
            role,
            title,
            when,
            contracts,
            references,
            guarantees,
            authorities,
        } => {
            verify_pattern_locators(repo_root, manifest, &id, &contracts, &references)?;
            manifest.patterns.insert(
                id.clone(),
                PatternSpec {
                    role,
                    title,
                    when_to_use: when,
                    contracts,
                    references,
                    guarantees,
                    authorities,
                },
            );
            manifest.save(manifest_path)?;
            println!(
                "Saved extension pattern '{id}' in {}",
                manifest_path.display()
            );
            Ok(0)
        }
    }
}

fn verify_pattern_locators(
    repo_root: &Path,
    manifest: &Manifest,
    id: &str,
    contracts: &[String],
    references: &[String],
) -> Result<()> {
    let scanner = WorkspaceScanner::from_manifest(manifest);
    let graph = scanner.scan(repo_root, manifest)?;
    for loc in contracts.iter().chain(references.iter()) {
        if let Some((path, sym)) = loc.split_once(':') {
            if !graph.file_declares_symbol(path, sym) {
                bail!("refusing to save pattern '{id}': AST symbol '{sym}' not found in '{path}'");
            }
        } else if !graph.files.contains_key(loc) && !repo_root.join(loc).exists() {
            bail!("refusing to save pattern '{id}': reference file '{loc}' does not exist");
        }
    }
    Ok(())
}

pub fn cmd_exempt(
    manifest_path: &Path,
    manifest: &mut Manifest,
    action: ExemptCommands,
    as_json: bool,
) -> Result<i32> {
    match action {
        ExemptCommands::Add {
            rule,
            target,
            reason,
        } => {
            let ex = Exemption {
                rule,
                target,
                reason,
            };
            if !manifest.exemptions.contains(&ex) {
                manifest.exemptions.push(ex);
            }
            manifest.save(manifest_path)?;
            println!("Recorded exemption in {}", manifest_path.display());
            Ok(0)
        }
        ExemptCommands::List => {
            if as_json {
                println!("{}", serde_json::to_string_pretty(&manifest.exemptions)?);
            } else if manifest.exemptions.is_empty() {
                println!("No active architectural exemptions.");
            } else {
                for ex in &manifest.exemptions {
                    println!("  [{}] {} — {}", ex.rule, ex.target, ex.reason);
                }
            }
            Ok(0)
        }
    }
}

pub fn cmd_arconis(
    repo_root: &Path,
    manifest: &Manifest,
    action: ArconisCommands,
    as_json: bool,
) -> Result<i32> {
    match action {
        ArconisCommands::Check { diagram } => {
            let report = check_arconis_diagram(repo_root, &diagram, manifest)?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&report)?);
                return Ok(if report.is_clean() { 0 } else { 1 });
            }
            if report.is_clean() {
                println!(
                    "arch arconis check: OK ({} source-linked items verified in {})",
                    report.linked_items, report.diagram_path
                );
                return Ok(0);
            }
            for item in report
                .missing_paths
                .iter()
                .chain(report.unresolved_anchors.iter())
                .chain(report.items_missing_backlink.iter())
                .chain(report.orphan_backlinks.iter())
            {
                println!("  * {item}");
            }
            Ok(1)
        }
        ArconisCommands::Emit { layer } => {
            let scanner = WorkspaceScanner::from_manifest(manifest);
            let graph = scanner.scan(repo_root, manifest)?;
            let canvas = emit_arconis_layer(manifest, &graph, &layer)?;
            let _ = writeln!(std::io::stdout(), "{canvas}");
            Ok(0)
        }
    }
}
