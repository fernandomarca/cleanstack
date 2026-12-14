//! `cleanstack`: creates and grows projects in the cleanstack architecture (ADR 0004). It only
//! edits files, so it is instant and works on a project that does not compile.

mod docs;
mod fields;
mod generate;
mod layout;
mod names;
mod new;
mod plan;
mod prompt;
mod sync;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{CommandFactory, Parser, Subcommand};

use crate::fields::Fields;
use crate::names::Names;
use crate::plan::Plan;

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
        /// The project's name, such as `shop` or `shop-api`; also its directory. Asked for when
        /// left out in a terminal.
        name: Option<String>,
        /// Only an API: no pages, session login or frontend toolchain (ADR 0006).
        #[arg(long)]
        api: bool,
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
    /// Rewrite the registries (outbox routing, `/api` routes and OpenAPI) from the folders on disk.
    Sync {
        /// The project root; found by walking up from the current directory by default.
        #[arg(long)]
        root: Option<PathBuf>,
        /// List the files that would change, without writing anything.
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Subcommand)]
enum Generate {
    /// A bounded context: a module in each core crate and its outbox route.
    Context {
        /// Its name in snake case, such as `billing`.
        name: String,
    },
    /// An aggregate with its value object, event, port, use case, adapters, migration and
    /// composition. Creates the context when it is missing.
    Aggregate {
        /// Its name in snake case, such as `invoice`.
        name: String,
        /// Its fields as `name:type`, such as `number total:int paid:bool due_on:date?`; types are
        /// string (the default), text, int, bool, date and uuid, and `?` makes one optional. A single
        /// `name:string` when none are given.
        fields: Vec<String>,
        /// The bounded context it belongs to, such as `billing`.
        #[arg(long, short)]
        context: String,
        /// The table name; the aggregate's name plus an `s` by default.
        #[arg(long)]
        table: Option<String>,
        /// Where its events go.
        #[arg(long, value_enum, default_value = "outbox")]
        events: generate::Events,
    },
    /// A use case skeleton (a command in the unit of work, or a query) and its composition.
    UseCase {
        /// Its action in snake case, such as `approve_invoice`.
        name: String,
        /// The bounded context it belongs to, such as `billing`.
        #[arg(long, short)]
        context: String,
        /// A read: no unit of work, a `Query` instead of a `Command`.
        #[arg(long)]
        query: bool,
    },
    /// A versioned integration event in the context's `integration.rs` (part of its published
    /// language), or the next version of one.
    Event {
        /// Its name in snake case, such as `invoice_paid`; its type becomes `<context>.<name>`.
        name: String,
        /// The bounded context that publishes it, such as `billing`.
        #[arg(long, short)]
        context: String,
        /// The version to add; versions after 1 sit beside the previous one.
        #[arg(long, default_value_t = 1)]
        version: u32,
    },
    /// A reaction in a context to another context's event: an anticorruption layer, an idempotent
    /// job and its test.
    Consumer {
        /// The context that reacts, such as `shipping`.
        context: String,
        /// The event it follows, as `<context>.<event>`, such as `billing.invoice_paid`.
        #[arg(long)]
        on: String,
        /// The version of the event it reads.
        #[arg(long, default_value_t = 1)]
        version: u32,
    },
    /// The whole stack of an aggregate: `g aggregate` and `g resource` in one go.
    Scaffold {
        /// The aggregate's name in snake case, such as `invoice`.
        name: String,
        /// Its fields as `name:type`, such as `number total:int paid:bool due_on:date?`; types are
        /// string (the default), text, int, bool, date and uuid, and `?` makes one optional. A single
        /// `name:string` when none are given.
        fields: Vec<String>,
        /// The bounded context it belongs to, such as `billing`. Created when missing.
        #[arg(long, short)]
        context: String,
        /// The table name; the aggregate's name plus an `s` by default.
        #[arg(long)]
        table: Option<String>,
        /// Where its events go.
        #[arg(long, value_enum, default_value = "outbox")]
        events: generate::Events,
        /// Put the `/api` unit in `api/<resource>/` instead of `api/<context>/<resource>/`.
        #[arg(long)]
        flat: bool,
        /// Also its pages: Inertia + React screens to list, create, edit and delete, at `/<resource>`.
        #[arg(long)]
        inertia: bool,
    },
    /// The `/api` resource of an aggregate made by `g aggregate`: its CRUD handlers, routes,
    /// OpenAPI and a feature test.
    Resource {
        /// The aggregate's name in snake case, such as `invoice`.
        name: String,
        /// The aggregate's fields, as given to `g aggregate`; read from its `Details` struct when
        /// none are given.
        fields: Vec<String>,
        /// The bounded context it belongs to, such as `billing`.
        #[arg(long, short)]
        context: String,
        /// Put the unit in `api/<resource>/` instead of `api/<context>/<resource>/`.
        #[arg(long)]
        flat: bool,
        /// Also its pages: Inertia + React screens to list, create, edit and delete, at `/<resource>`.
        #[arg(long)]
        inertia: bool,
    },
}

fn main() -> ExitCode {
    let outcome = match Cli::parse().command {
        Command::New { name, api } => new::project(name, api),
        Command::Completions { shell } => {
            clap_complete::generate(shell, &mut Cli::command(), "cleanstack", &mut std::io::stdout());
            Ok(())
        }
        Command::Generate { what, root, dry_run } => run(Some(what), root, dry_run),
        Command::Sync { root, dry_run } => run(None, root, dry_run),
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

/// Runs a generator, or none for `cleanstack sync`, then rewrites the registries.
fn run(what: Option<Generate>, root: Option<PathBuf>, dry_run: bool) -> Result<(), String> {
    let root = match root {
        Some(root) => root,
        None => project_root()?,
    };
    if what.is_some() {
        layout::check(&root)?;
    }
    let wants_pages = matches!(
        what,
        Some(Generate::Scaffold { inertia: true, .. } | Generate::Resource { inertia: true, .. })
    );
    if wants_pages && layout::is_api(&root) {
        return Err(
            "this project serves only an API (`stack = \"api\"` in cleanstack.toml), so it has no pages: leave out \
             `--inertia`"
                .to_owned(),
        );
    }
    let mut plan = Plan::new(root);

    let next_steps = match what {
        None => "The registries match the folders.".to_owned(),
        Some(Generate::Context { name }) => {
            let names = Names::new(&name, &name, None)?;
            generate::context(&mut plan, &names)?;
            format!(
                "Generated the `{name}` context.\n\n\
                 Next: describe it in docs/glossary.md (its section is there) and draw it in the diagram\n\
                 of docs/context-map.md."
            )
        }
        Some(Generate::Aggregate {
            name,
            fields,
            context,
            table,
            events,
        }) => {
            let names = Names::new(&name, &context, table.as_deref())?;
            generate::aggregate(&mut plan, &names, &prompt::fields(&name, fields)?, events)?;
            aggregate_next_steps(&names)
        }
        Some(Generate::Scaffold {
            name,
            fields,
            context,
            table,
            events,
            flat,
            inertia,
        }) => {
            let names = Names::new(&name, &context, table.as_deref())?;
            generate::scaffold(
                &mut plan,
                &names,
                &prompt::fields(&name, fields)?,
                events,
                flat,
                inertia,
            )?;
            format!(
                "Generated `{name}` in `{context}`, from the domain to `/api/{url}`.\n\n\
                 Next steps:\n  \
                 1. laravel migrate   (creates the `{table}` table)\n  \
                 2. cargo test -p domain -p application && cargo test --test {plural}\n  \
                 3. Describe `{pascal}` in docs/glossary.md and its events in docs/context-map.md (their\n     \
                 rows are there, in both languages).",
                pascal = names.pascal,
                url = names.url,
                table = names.table,
                plural = names.plural,
            )
        }
        Some(Generate::Event { name, context, version }) => {
            let names = Names::new(&name, &context, None)?;
            generate::event(&mut plan, &names, version)?;
            format!(
                "Generated `{context}.{name}` v{version} in core/infrastructure/src/{context}/integration.rs.\n\n\
                 Next steps:\n  \
                 1. Publish it: `crate::outbox::record(&{pascal}V{version} {{ id }})` from the context's event publisher.\n  \
                 2. React to it in core/infrastructure/src/{context}/delivery.rs, or in other contexts with `cleanstack g consumer`.\n  \
                 3. Describe its payload in docs/context-map.md (its row is there).",
                pascal = names.pascal,
            )
        }
        Some(Generate::Consumer { context, on, version }) => {
            let job = generate::consumer(&mut plan, &context, &on, version)?;
            format!(
                "Generated `{context}`'s reaction to `{on}` v{version}: the `{job}` job, run once per message.\n\n\
                 Next steps:\n  \
                 1. Read the fields you need in core/infrastructure/src/{context}/consumers/, and run one of\n     \
                 {context}'s use cases in the job.\n\n\
                 The reaction is noted beside the event in docs/context-map.md, when the event is listed there."
            )
        }
        Some(Generate::UseCase { name, context, query }) => {
            let names = Names::new(&name, &context, None)?;
            generate::use_case(&mut plan, &names, query)?;
            format!(
                "Generated the `{name}` use case in `{context}`; call it with `use_cases::{context}::{name}()`.\n\n\
                 Next: give it its fields and ports, then cargo test -p application, and describe it in\n\
                 docs/glossary.md (its row is there)."
            )
        }
        Some(Generate::Resource {
            name,
            fields,
            context,
            flat,
            inertia,
        }) => {
            let names = Names::new(&name, &context, None)?;
            let fields = if fields.is_empty() {
                None
            } else {
                Some(Fields::parse(&fields)?)
            };
            generate::resource(&mut plan, &names, fields.as_ref(), flat, inertia)?;
            let wired_by_context = !flat
                && ["routes.rs", "openapi.rs"].iter().all(|file| {
                    plan.files(&format!("src/http/handlers/api/{context}"))
                        .iter()
                        .any(|name| name == file)
                });
            let note = if wired_by_context {
                format!(
                    "\n\nNote: `{context}` has its own routes.rs and openapi.rs, so it wires its resources: add \
                     `{plural}` there.",
                    plural = names.plural
                )
            } else {
                String::new()
            };
            format!(
                "Generated `/api/{url}` for `{name}` in `{context}`.\n\n\
                 Next steps:\n  \
                 1. laravel migrate   (if the `{table}` table is new)\n  \
                 2. cargo test --test {plural}   (and `cargo test --test openapi`){note}",
                url = names.url,
                table = names.table,
                plural = names.plural,
            )
        }
    };

    for warning in sync::sync(&mut plan)? {
        eprintln!("warning: {warning}");
    }

    if dry_run {
        plan.preview();
        return Ok(());
    }

    plan.apply()?;
    println!("\n{next_steps}");

    Ok(())
}

/// `cleanstack upgrade`: what changed since the project's layout, then the registries rewritten; with
/// `done`, the current layout recorded.
fn upgrade(root: Option<PathBuf>, done: bool) -> Result<(), String> {
    let root = match root {
        Some(root) => root,
        None => project_root()?,
    };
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
    run(None, Some(root), false)?;
    println!("\nOnce the changes above are made, run `cleanstack upgrade --done`.");

    Ok(())
}

fn aggregate_next_steps(names: &Names) -> String {
    let Names {
        aggregate,
        pascal,
        context,
        table,
        ..
    } = names;

    format!(
        "Generated `{aggregate}` in the `{context}` context.\n\n\
         Next steps:\n  \
         1. cargo test -p domain -p application\n  \
         2. laravel migrate   (creates the `{table}` table)\n  \
         3. Expose it over HTTP: cleanstack g resource {aggregate} -c {context}\n  \
         4. Add a contract for `{pascal}Repository` in core/application/src/testing/contract.rs.\n  \
         5. Describe `{pascal}` in docs/glossary.md and its events in docs/context-map.md (their rows\n     \
         are there, in both languages)."
    )
}

/// The nearest directory, from the current one up, that holds a cleanstack project.
fn project_root() -> Result<PathBuf, String> {
    let current = std::env::current_dir().map_err(|error| error.to_string())?;

    current
        .ancestors()
        .find(|directory| is_project(directory))
        .map(Path::to_path_buf)
        .ok_or_else(|| {
            "not inside a cleanstack project (no core/domain/src/lib.rs above the current \
             directory); pass --root"
                .to_owned()
        })
}

fn is_project(directory: &Path) -> bool {
    directory.join("core/domain/src/lib.rs").is_file()
}
