//! `cleanstack`: creates and grows projects in the cleanstack architecture (ADR 0004). It only
//! edits files, so it is instant and works on a project that does not compile.

mod actions;
#[cfg(feature = "mcp")]
mod describe;
mod docs;
mod fields;
mod generate;
mod layout;
#[cfg(feature = "mcp")]
mod mcp;
mod names;
mod new;
mod plan;
mod prompt;
mod sync;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{CommandFactory, Parser, Subcommand};

use crate::actions::{Generate, Outcome};

#[derive(Parser)]
#[command(
    name = "cleanstack",
    version,
    about = "Create a cleanstack project and grow it one module at a time"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Create a project with the foundation and the `identity` context, and nothing else.
    New {
        /// The project's name, such as `shop` or `shop-api`; also its directory. `.` creates it in the
        /// current directory, when empty, with that directory's name. Asked for when left out in a
        /// terminal.
        name: Option<String>,
        /// Only an API: no frontend toolchain (and, on Laravel for Rust, no pages or session login).
        #[arg(long)]
        api: bool,
        /// The framework to build on: `laravel-rust` (the default) or `axum` (ADR 0008; the
        /// same core and `/api` generators, and Inertia pages; generating pages is the next slice).
        #[arg(long, default_value = "laravel-rust", value_parser = ["laravel-rust", "axum"])]
        framework: String,
    },
    /// Generate code in the current project.
    #[command(visible_alias = "g")]
    Generate {
        #[command(subcommand)]
        what: Generate,
        /// The project root; found by walking up from the current directory by default.
        #[arg(long, global = true)]
        root: Option<PathBuf>,
        /// List the files that would change, without writing anything.
        #[arg(long, global = true)]
        dry_run: bool,
    },
    /// Show what changed since the project's layout (in `cleanstack.toml`) and rewrite the registries;
    /// `--done` records the current layout once the changes are made.
    Upgrade {
        /// The project root; found by walking up from the current directory by default.
        #[arg(long)]
        root: Option<PathBuf>,
        /// Record that the project now follows the current layout.
        #[arg(long)]
        done: bool,
    },
    /// Print the completion script for a shell, such as `cleanstack completions fish > ~/.config/fish/completions/cleanstack.fish`.
    Completions { shell: clap_complete::Shell },
    /// Serve the CLI to coding agents over the Model Context Protocol, on stdin and stdout.
    #[cfg(feature = "mcp")]
    Mcp,
    /// Rewrite the registries (outbox routing, `/api` routes and OpenAPI; on Axum also the
    /// migration list and the queue's consumer jobs) from the folders on disk.
    Sync {
        /// The project root; found by walking up from the current directory by default.
        #[arg(long)]
        root: Option<PathBuf>,
        /// List the files that would change, without writing anything.
        #[arg(long)]
        dry_run: bool,
    },
}

fn main() -> ExitCode {
    let outcome = match Cli::parse().command {
        Command::New { name, api, framework } => prompt::project_name(name, new::is_package_name)
            .and_then(|name| new::project(Path::new(""), &name, api, &framework))
            .map(|outcome| print(&outcome)),
        Command::Completions { shell } => {
            clap_complete::generate(shell, &mut Cli::command(), "cleanstack", &mut std::io::stdout());
            Ok(())
        }
        Command::Generate { what, root, dry_run } => find_root(root)
            .and_then(|root| actions::run(Some(what), root, dry_run))
            .map(|outcome| print(&outcome)),
        Command::Sync { root, dry_run } => find_root(root)
            .and_then(|root| actions::run(None, root, dry_run))
            .map(|outcome| print(&outcome)),
        #[cfg(feature = "mcp")]
        Command::Mcp => mcp::serve(),
        Command::Upgrade { root, done } => upgrade(root, done),
    };

    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

/// The given root, or the project around the current directory.
fn find_root(root: Option<PathBuf>) -> Result<PathBuf, String> {
    match root {
        Some(root) => Ok(root),
        None => actions::project_root(&std::env::current_dir().map_err(|error| error.to_string())?),
    }
}

fn print(outcome: &Outcome) {
    let (create, update) = if outcome.dry_run {
        ("would create", "would update")
    } else {
        ("created", "updated")
    };

    for file in &outcome.created {
        println!("  {create}  {file}");
    }
    for file in &outcome.updated {
        println!("  {update}  {file}");
    }
    for warning in &outcome.warnings {
        eprintln!("warning: {warning}");
    }

    if !outcome.dry_run {
        println!("\n{}", outcome.next_steps);
    } else if outcome.created.is_empty() && outcome.updated.is_empty() {
        println!("  nothing to change");
    }
}

/// `cleanstack upgrade`: what changed since the project's layout, then the registries rewritten; with
/// `done`, the current layout recorded.
fn upgrade(root: Option<PathBuf>, done: bool) -> Result<(), String> {
    let root = find_root(root)?;
    let layout = layout::of(&root)?.unwrap_or(1);

    if done {
        layout::record(&root)?;
        println!("Recorded layout {} in cleanstack.toml.", layout::CURRENT);
        return Ok(());
    }

    let changes = layout::changes_since(layout);
    if changes.is_empty() {
        println!("This project already has layout {}.", layout::CURRENT);
        return Ok(());
    }

    for (version, change) in changes {
        println!(
            "Layout {version}:\n{}\n",
            change
                .lines()
                .map(|line| format!("  {line}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
    }
    print(&actions::run(None, root, false)?);
    println!("\nOnce the changes above are made, run `cleanstack upgrade --done`.");

    Ok(())
}
