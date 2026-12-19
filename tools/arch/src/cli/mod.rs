pub mod args;
pub mod check_and_mutate;
pub mod inspect;
pub mod queries;
pub mod report;

use anyhow::{Context, Result};

pub use crate::cli::args::{
    ArconisCommands, Cli, Commands, ComponentCommands, ExemptCommands, PatternCommands,
};
use crate::cli::check_and_mutate::{
    CheckArgs, cmd_arconis, cmd_check, cmd_component, cmd_exempt, cmd_pattern,
};
use crate::cli::inspect::{cmd_graph, cmd_inspect};
use crate::cli::queries::{cmd_brief, cmd_overview, cmd_patterns};
use crate::domain::manifest::Manifest;

pub fn run(cli: Cli) -> Result<i32> {
    let repo_root = cli
        .root
        .canonicalize()
        .with_context(|| format!("invalid repository root {}", cli.root.display()))?;
    let manifest_path = if cli.manifest.is_absolute() {
        cli.manifest.clone()
    } else {
        repo_root.join(&cli.manifest)
    };
    let mut manifest = Manifest::load(&manifest_path)?;

    match cli.command {
        Commands::Overview => cmd_overview(&repo_root, &manifest, cli.json),
        Commands::Brief { target } => cmd_brief(&repo_root, &manifest, &target, cli.json),
        Commands::Patterns { role } => {
            cmd_patterns(&repo_root, &manifest, role.as_deref(), cli.json)
        }
        Commands::Inspect { target } => cmd_inspect(&repo_root, &manifest, &target, cli.json),
        Commands::Graph { component } => {
            cmd_graph(&repo_root, &manifest, component.as_deref(), cli.json)
        }
        Commands::Check {
            component,
            changed,
            summary,
        } => cmd_check(
            &repo_root,
            &manifest_path,
            &manifest,
            CheckArgs {
                component: component.as_deref(),
                changed_only: changed,
                summary_only: summary,
                as_json: cli.json,
            },
        ),
        Commands::Component { action } => {
            cmd_component(&repo_root, &manifest_path, &mut manifest, action)
        }
        Commands::Pattern { action } => {
            cmd_pattern(&repo_root, &manifest_path, &mut manifest, action)
        }
        Commands::Exempt { action } => cmd_exempt(&manifest_path, &mut manifest, action, cli.json),
        Commands::Arconis { action } => cmd_arconis(&repo_root, &manifest, action, cli.json),
    }
}
