//! What the commands do, apart from how they show it: the command line prints an [`Outcome`], and
//! the MCP server (ADR 0007) returns it. Nothing here writes to stdout, which carries the MCP protocol.

use std::path::{Path, PathBuf};

use clap::Subcommand;

use crate::fields::Fields;
use crate::generate::Events;
use crate::layout::Framework;
use crate::names::Names;
use crate::plan::Plan;
use crate::{generate, layout, prompt, sync};

/// What a command did, or would do in a dry run.
#[derive(Debug)]
#[cfg_attr(feature = "mcp", derive(serde::Serialize, schemars::JsonSchema))]
pub struct Outcome {
    /// The project's root directory.
    #[cfg_attr(not(feature = "mcp"), expect(dead_code, reason = "only the MCP server tells where"))]
    pub root: PathBuf,
    /// New files, relative to the root.
    pub created: Vec<String>,
    /// Files that already existed and changed, relative to the root.
    pub updated: Vec<String>,
    /// What went well enough to continue, but needs attention.
    pub warnings: Vec<String>,
    /// What was done and what to do next.
    pub next_steps: String,
    /// Whether nothing was written.
    pub dry_run: bool,
}

#[derive(Subcommand)]
pub enum Generate {
    /// A bounded context: a module in each core crate and its outbox route.
    Context(ContextArgs),
    /// An aggregate with its value object, event, port, use case, adapters, migration and
    /// composition. Creates the context when it is missing.
    Aggregate(AggregateArgs),
    /// A use case skeleton (a command in the unit of work, or a query) and its composition.
    UseCase(UseCaseArgs),
    /// A versioned integration event in the context's `integration.rs` (part of its published
    /// language), or the next version of one.
    Event(EventArgs),
    /// A reaction in a context to another context's event: an anticorruption layer, an idempotent
    /// job and its test.
    Consumer(ConsumerArgs),
    /// The whole stack of an aggregate: `g aggregate` and `g resource` in one go.
    Scaffold(ScaffoldArgs),
    /// The `/api` resource of an aggregate made by `g aggregate`: its CRUD handlers, routes,
    /// OpenAPI and a feature test.
    Resource(ResourceArgs),
}

#[derive(clap::Args)]
#[cfg_attr(
    feature = "mcp",
    derive(serde::Deserialize, schemars::JsonSchema),
    serde(deny_unknown_fields)
)]
pub struct ContextArgs {
    /// Its name in snake case, such as `billing`.
    pub name: String,
}

#[derive(clap::Args)]
#[cfg_attr(
    feature = "mcp",
    derive(serde::Deserialize, schemars::JsonSchema),
    serde(deny_unknown_fields)
)]
pub struct AggregateArgs {
    /// Its name in snake case, such as `invoice`.
    pub name: String,
    /// Its fields as `name:type`, such as `number total:int paid:bool due_on:date?`; types are
    /// string (the default), text, int, bool, date and uuid, and `?` makes one optional. A single
    /// `name:string` when none are given.
    #[cfg_attr(feature = "mcp", serde(default))]
    pub fields: Vec<String>,
    /// The bounded context it belongs to, such as `billing`.
    #[arg(long, short)]
    pub context: String,
    /// The table name; the aggregate's name plus an `s` by default.
    #[arg(long)]
    #[cfg_attr(feature = "mcp", serde(default))]
    pub table: Option<String>,
    /// Where its events go.
    #[arg(long, value_enum, default_value = "outbox")]
    #[cfg_attr(feature = "mcp", serde(default))]
    pub events: Events,
}

#[derive(clap::Args)]
#[cfg_attr(
    feature = "mcp",
    derive(serde::Deserialize, schemars::JsonSchema),
    serde(deny_unknown_fields)
)]
pub struct UseCaseArgs {
    /// Its action in snake case, such as `approve_invoice`.
    pub name: String,
    /// The bounded context it belongs to, such as `billing`.
    #[arg(long, short)]
    pub context: String,
    /// A read: no unit of work, a `Query` instead of a `Command`.
    #[arg(long)]
    #[cfg_attr(feature = "mcp", serde(default))]
    pub query: bool,
}

#[derive(clap::Args)]
#[cfg_attr(
    feature = "mcp",
    derive(serde::Deserialize, schemars::JsonSchema),
    serde(deny_unknown_fields)
)]
pub struct EventArgs {
    /// Its name in snake case, such as `invoice_paid`; its type becomes `<context>.<name>`.
    pub name: String,
    /// The bounded context that publishes it, such as `billing`.
    #[arg(long, short)]
    pub context: String,
    /// The version to add; versions after 1 sit beside the previous one.
    #[arg(long, default_value_t = 1)]
    #[cfg_attr(feature = "mcp", serde(default = "first_version"))]
    pub version: u32,
}

#[derive(clap::Args)]
#[cfg_attr(
    feature = "mcp",
    derive(serde::Deserialize, schemars::JsonSchema),
    serde(deny_unknown_fields)
)]
pub struct ConsumerArgs {
    /// The context that reacts, such as `shipping`.
    pub context: String,
    /// The event it follows, as `<context>.<event>`, such as `billing.invoice_paid`.
    #[arg(long)]
    pub on: String,
    /// The version of the event it reads.
    #[arg(long, default_value_t = 1)]
    #[cfg_attr(feature = "mcp", serde(default = "first_version"))]
    pub version: u32,
}

#[derive(clap::Args)]
#[cfg_attr(
    feature = "mcp",
    derive(serde::Deserialize, schemars::JsonSchema),
    serde(deny_unknown_fields)
)]
pub struct ScaffoldArgs {
    /// The aggregate's name in snake case, such as `invoice`.
    pub name: String,
    /// Its fields as `name:type`, such as `number total:int paid:bool due_on:date?`; types are
    /// string (the default), text, int, bool, date and uuid, and `?` makes one optional. A single
    /// `name:string` when none are given.
    #[cfg_attr(feature = "mcp", serde(default))]
    pub fields: Vec<String>,
    /// The bounded context it belongs to, such as `billing`. Created when missing.
    #[arg(long, short)]
    pub context: String,
    /// The table name; the aggregate's name plus an `s` by default.
    #[arg(long)]
    #[cfg_attr(feature = "mcp", serde(default))]
    pub table: Option<String>,
    /// Where its events go.
    #[arg(long, value_enum, default_value = "outbox")]
    #[cfg_attr(feature = "mcp", serde(default))]
    pub events: Events,
    /// Put the `/api` unit in `api/<resource>/` instead of `api/<context>/<resource>/`.
    #[arg(long)]
    #[cfg_attr(feature = "mcp", serde(default))]
    pub flat: bool,
    /// Also its pages: Inertia + React screens to list, create, edit and delete, at `/<resource>`
    /// (Laravel for Rust full-stack projects; generating Axum pages is the next slice of phase 3 of ADR 0008).
    #[arg(long)]
    #[cfg_attr(feature = "mcp", serde(default))]
    pub inertia: bool,
}

#[derive(clap::Args)]
#[cfg_attr(
    feature = "mcp",
    derive(serde::Deserialize, schemars::JsonSchema),
    serde(deny_unknown_fields)
)]
pub struct ResourceArgs {
    /// The aggregate's name in snake case, such as `invoice`.
    pub name: String,
    /// The aggregate's fields, as given to `g aggregate`; read from its `Details` struct when
    /// none are given.
    #[cfg_attr(feature = "mcp", serde(default))]
    pub fields: Vec<String>,
    /// The bounded context it belongs to, such as `billing`.
    #[arg(long, short)]
    pub context: String,
    /// Put the unit in `api/<resource>/` instead of `api/<context>/<resource>/`.
    #[arg(long)]
    #[cfg_attr(feature = "mcp", serde(default))]
    pub flat: bool,
    /// Also its pages: Inertia + React screens to list, create, edit and delete, at `/<resource>`
    /// (Laravel for Rust full-stack projects; generating Axum pages is the next slice of phase 3 of ADR 0008).
    #[arg(long)]
    #[cfg_attr(feature = "mcp", serde(default))]
    pub inertia: bool,
}

#[cfg(feature = "mcp")]
fn first_version() -> u32 {
    1
}

/// Runs a generator, or none for `cleanstack sync`, then rewrites the registries. The
/// project's framework (ADR 0008) chooses the stubs and registries; the commands are the
/// same on both, except generating pages (`--inertia`), which Axum gets in the next
/// slice of phase 3 — an Axum full-stack project therefore grows its `/api` exactly
/// like an Axum `--api` one for now, beside the pages it starts with.
pub fn run(what: Option<Generate>, root: PathBuf, dry_run: bool) -> Result<Outcome, String> {
    if let Some(framework) = layout::framework(&root)
        && !layout::FRAMEWORKS.contains(&framework.as_str())
    {
        return Err(format!(
            "this project is built on `{framework}`, and this cleanstack generates only for {:?}",
            layout::FRAMEWORKS
        ));
    }
    let framework = Framework::of(&root);
    let mut warnings = Vec::new();
    if what.is_some() {
        warnings.extend(layout::check(&root)?);
    }
    let wants_pages = matches!(
        what,
        Some(
            Generate::Scaffold(ScaffoldArgs { inertia: true, .. })
                | Generate::Resource(ResourceArgs { inertia: true, .. })
        )
    );
    if wants_pages && framework == Framework::Axum {
        return Err(
            "this is an Axum project: generating pages (`--inertia`) is the next slice of phase 3 of ADR 0008, \
             so `--inertia` has nothing to generate yet; leave it out and the `/api` resource is generated"
                .to_owned(),
        );
    }
    if wants_pages && layout::is_api(&root) {
        return Err(
            "this project serves only an API (`stack = \"api\"` in cleanstack.toml), so it has no pages: leave out \
             `--inertia`"
                .to_owned(),
        );
    }
    // How the project runs its migrations, for the next steps below.
    let migrate = match framework {
        Framework::LaravelRust => "laravel migrate",
        Framework::Axum => "cargo run -- migrate",
    };
    let mut plan = Plan::new(root);

    let next_steps = match what {
        None => "The registries match the folders.".to_owned(),
        Some(Generate::Context(ContextArgs { name })) => {
            let names = Names::new(&name, &name, None)?;
            generate::context(&mut plan, &names)?;
            format!(
                "Generated the `{name}` context.\n\n\
                 Next: describe it in docs/glossary.md (its section is there) and draw it in the diagram\n\
                 of docs/context-map.md."
            )
        }
        Some(Generate::Aggregate(AggregateArgs {
            name,
            fields,
            context,
            table,
            events,
        })) => {
            let names = Names::new(&name, &context, table.as_deref())?;
            generate::aggregate(&mut plan, &names, &prompt::fields(&name, fields)?, events)?;
            aggregate_next_steps(&names, migrate)
        }
        Some(Generate::Scaffold(ScaffoldArgs {
            name,
            fields,
            context,
            table,
            events,
            flat,
            inertia,
        })) => {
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
                 1. {migrate}   (creates the `{table}` table)\n  \
                 2. cargo test -p domain -p application && cargo test --test {plural}\n  \
                 3. Describe `{pascal}` in docs/glossary.md and its events in docs/context-map.md (their\n     \
                 rows are there, in both languages).",
                pascal = names.pascal,
                url = names.url,
                table = names.table,
                plural = names.plural,
            )
        }
        Some(Generate::Event(EventArgs { name, context, version })) => {
            let names = Names::new(&name, &context, None)?;
            generate::event(&mut plan, &names, version)?;
            format!(
                "Generated `{context}.{name}` v{version} in core/infrastructure/src/{context}/integration.rs.\n\n\
                 Next steps:\n  \
                 1. Publish it: `{record}` from the context's event publisher.\n  \
                 2. React to it in core/infrastructure/src/{context}/delivery.rs, or in other contexts with `cleanstack g consumer`.\n  \
                 3. Describe its payload in docs/context-map.md (its row is there).",
                record = match framework {
                    Framework::LaravelRust => {
                        format!("crate::outbox::record(&{}V{version} {{ id }})", names.pascal)
                    }
                    Framework::Axum => {
                        format!("crate::outbox::record(&self.db, &{}V{version} {{ id }})", names.pascal)
                    }
                },
            )
        }
        Some(Generate::Consumer(ConsumerArgs { context, on, version })) => {
            let job = generate::consumer(&mut plan, &context, &on, version)?;
            format!(
                "Generated `{context}`'s reaction to `{on}` v{version}: the `{job}` job, run once per message.\n\n\
                 Next steps:\n  \
                 1. Read the fields you need in core/infrastructure/src/{context}/consumers/, and run one of\n     \
                 {context}'s use cases in the job.\n\n\
                 The reaction is noted beside the event in docs/context-map.md, when the event is listed there."
            )
        }
        Some(Generate::UseCase(UseCaseArgs { name, context, query })) => {
            let names = Names::new(&name, &context, None)?;
            generate::use_case(&mut plan, &names, query)?;
            format!(
                "Generated the `{name}` use case in `{context}`; call it with `use_cases::{context}::{name}({call})`.\n\n\
                 Next: give it its fields and ports, then cargo test -p application, and describe it in\n\
                 docs/glossary.md (its row is there).",
                call = match (framework, query) {
                    (Framework::Axum, false) => "&db",
                    _ => "",
                },
            )
        }
        Some(Generate::Resource(ResourceArgs {
            name,
            fields,
            context,
            flat,
            inertia,
        })) => {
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
                 1. {migrate}   (if the `{table}` table is new)\n  \
                 2. cargo test --test {plural}   (and `cargo test --test openapi`){note}",
                url = names.url,
                table = names.table,
                plural = names.plural,
            )
        }
    };

    warnings.extend(sync::sync(&mut plan)?);
    if !dry_run {
        warnings.extend(plan.apply()?);
    }
    let (created, updated) = plan.files_changed();

    Ok(Outcome {
        root: plan.root().to_path_buf(),
        created,
        updated,
        warnings,
        next_steps,
        dry_run,
    })
}

fn aggregate_next_steps(names: &Names, migrate: &str) -> String {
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
         2. {migrate}   (creates the `{table}` table)\n  \
         3. Expose it over HTTP: cleanstack g resource {aggregate} -c {context}\n  \
         4. Add a contract for `{pascal}Repository` in core/application/src/testing/contract.rs.\n  \
         5. Describe `{pascal}` in docs/glossary.md and its events in docs/context-map.md (their rows\n     \
         are there, in both languages)."
    )
}

/// The nearest directory, from `start` up, that holds a cleanstack project.
pub fn project_root(start: &Path) -> Result<PathBuf, String> {
    start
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
    // An Axum project's cleanstack.toml records its framework, which marks the root
    // (ADR 0008).
    directory.join("core/domain/src/lib.rs").is_file() || layout::framework(directory).as_deref() == Some("axum")
}
