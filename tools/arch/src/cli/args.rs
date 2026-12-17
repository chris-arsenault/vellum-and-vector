use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "arch",
    about = "AST-backed software architecture manifest, agent briefing CLI, and SOLID OOP boundary verifier"
)]
pub struct Cli {
    /// Repository root directory (defaults to current working directory)
    #[arg(long, global = true, default_value = ".")]
    pub root: PathBuf,

    /// Manifest path relative to root (or absolute)
    #[arg(long, global = true, default_value = "architecture.toml")]
    pub manifest: PathBuf,

    /// Emit machine-readable JSON output
    #[arg(long, global = true)]
    pub json: bool,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// High-level overview of roles, components, AST metrics, and observed dependencies
    Overview,

    /// Pre-edit architectural briefing for a component ID or repository file path
    Brief {
        /// Component ID (e.g. copperhead.families) or file path (e.g. families/islands.py)
        target: String,
    },

    /// Query approved extension patterns (all or filtered by role)
    Patterns {
        /// Optional role filter (e.g. family, catalogue, process)
        role: Option<String>,
    },

    /// Deep AST inspection (types, protocols, @override, immutability, LCOM4 cohesion, functions)
    Inspect {
        /// Component ID or file path
        target: String,
    },

    /// Show declared vs observed component dependency edges
    Graph {
        /// Optional component ID to focus inbound and outbound edges
        #[arg(long)]
        component: Option<String>,
    },

    /// Verify manifest integrity, Clean Architecture boundaries, SOLID OOP rules, and Clean Code standards
    Check {
        /// Restrict violations to a single component
        #[arg(long)]
        component: Option<String>,

        /// Restrict violations to Git-modified/untracked files
        #[arg(long)]
        changed: bool,

        /// Print the grouped executive violation scoreboard without per-line detail
        #[arg(long)]
        summary: bool,
    },

    /// CLI-owned component mutations (validates paths and contracts against AST before saving)
    Component {
        #[command(subcommand)]
        action: ComponentCommands,
    },

    /// CLI-owned extension pattern mutations (validates contract & reference symbols in AST)
    Pattern {
        #[command(subcommand)]
        action: PatternCommands,
    },

    /// CLI-owned explicit exemptions (stored in manifest with mandatory justification)
    Exempt {
        #[command(subcommand)]
        action: ExemptCommands,
    },

    /// Arconis diagram repository-link verification and architecture layer emission
    Arconis {
        #[command(subcommand)]
        action: ArconisCommands,
    },
}

#[derive(Debug, Subcommand)]
pub enum ComponentCommands {
    /// Register or update a component in architecture.toml
    Set {
        id: String,
        #[arg(long)]
        role: String,
        #[arg(long)]
        responsibility: String,
        #[arg(long = "path", required = true)]
        paths: Vec<String>,
        #[arg(long = "exclude")]
        exclude_paths: Vec<String>,
        #[arg(long = "contract")]
        public_contracts: Vec<String>,
        #[arg(long = "allow")]
        may_depend_on: Vec<String>,
        #[arg(long = "forbid")]
        forbid_depend_on: Vec<String>,
        #[arg(long = "authority")]
        authorities: Vec<String>,
    },
    /// Remove a component from architecture.toml
    Remove { id: String },
}

#[derive(Debug, Subcommand)]
pub enum PatternCommands {
    /// Register or update an approved extension pattern in architecture.toml
    Set {
        id: String,
        #[arg(long)]
        role: String,
        #[arg(long)]
        title: String,
        #[arg(long)]
        when: String,
        #[arg(long = "contract")]
        contracts: Vec<String>,
        #[arg(long = "reference")]
        references: Vec<String>,
        #[arg(long = "guarantee")]
        guarantees: Vec<String>,
        #[arg(long = "authority")]
        authorities: Vec<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum ExemptCommands {
    /// Add a justified exemption to architecture.toml
    Add {
        #[arg(long)]
        rule: String,
        #[arg(long)]
        target: String,
        #[arg(long)]
        reason: String,
    },
    /// List active exemptions in architecture.toml
    List,
}

#[derive(Debug, Subcommand)]
pub enum ArconisCommands {
    /// Verify diagram `source`/`anchor` targets in AST and bidirectional `Arconis:` source comments
    Check {
        #[arg(default_value = "docs/architecture/subsystems.arconis")]
        diagram: String,
    },
    /// Emit Arconis canvas statements for the declared architecture and observed AST dependencies
    Emit {
        #[arg(long, default_value = "arch_model")]
        layer: String,
    },
}
