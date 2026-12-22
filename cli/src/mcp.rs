//! `cleanstack mcp`: the CLI as tools for coding agents, over the Model Context Protocol on stdin
//! and stdout (ADR 0007). Each tool runs the same action as its command and returns the outcome.
//! Tools are synchronous and the runtime has one thread, so calls run one at a time.

use std::path::{Path, PathBuf};

use rmcp::handler::server::wrapper::{Json, Parameters};
use rmcp::transport::stdio;
use rmcp::{ServerHandler, ServiceExt, tool, tool_handler, tool_router};
use schemars::JsonSchema;
use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer, Serialize};

use crate::actions::{
    self, AggregateArgs, ConsumerArgs, ContextArgs, EventArgs, Generate, Outcome, ResourceArgs, ScaffoldArgs,
    UseCaseArgs,
};
use crate::{describe, layout, new};

/// Serves until the client closes stdin.
pub fn serve() -> Result<(), String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;

    runtime.block_on(async {
        let server = Server.serve(stdio()).await.map_err(|error| error.to_string())?;
        server.waiting().await.map_err(|error| error.to_string())?;
        Ok(())
    })
}

struct Server;

type Reply<T> = Result<Json<T>, String>;

/// A command's arguments, with the two every command on a project takes.
#[derive(JsonSchema)]
struct Call<T> {
    #[schemars(flatten)]
    arguments: T,
    /// A directory inside the project; the client's project directory by default.
    root: Option<PathBuf>,
    /// List the files that would change, without writing anything.
    #[schemars(default)]
    dry_run: bool,
}

// By hand because serde cannot refuse unknown arguments, such as a misspelled one, in a struct
// with a flattened field...
impl<'de, T: DeserializeOwned> Deserialize<'de> for Call<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let mut values = serde_json::Map::deserialize(deserializer)?;
        let root = values.remove("root").unwrap_or_default();
        let dry_run = values.remove("dry_run").unwrap_or(false.into());

        Ok(Self {
            arguments: serde_json::from_value(values.into()).map_err(D::Error::custom)?,
            root: serde_json::from_value(root).map_err(D::Error::custom)?,
            dry_run: serde_json::from_value(dry_run).map_err(D::Error::custom)?,
        })
    }
}

impl<T> Call<T> {
    fn generate(self, what: impl FnOnce(T) -> Generate) -> Reply<Outcome> {
        let root = project_root(self.root.as_deref())?;
        actions::run(Some(what(self.arguments)), root, self.dry_run).map(Json)
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NoArguments {}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct OnProject {
    /// A directory inside the project; the client's project directory by default.
    root: Option<PathBuf>,
}

fn laravel_rust() -> String {
    "laravel-rust".to_owned()
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NewProject {
    /// The project's name, such as `shop` or `shop-api`; also its directory. `.` creates it in
    /// `parent` itself, when empty, with that directory's name.
    name: String,
    /// Only an API: no frontend toolchain (and, on Laravel for Rust, no pages or session login).
    #[serde(default)]
    api: bool,
    /// The framework to build on: `laravel-rust` (the default) or `axum` (ADR 0008; the
    /// same core and `/api` generators, and Inertia pages; generating pages is the next slice).
    #[serde(default = "laravel_rust")]
    framework: String,
    /// Where to create the project's directory; the client's project directory by default.
    parent: Option<PathBuf>,
}

#[derive(Serialize, JsonSchema)]
struct UpgradeNotes {
    /// The project's layout; null when the project does not record one.
    layout: Option<u32>,
    /// The layout this CLI generates.
    current_layout: u32,
    /// What to change by hand, oldest first; empty when the project is up to date. Then run
    /// `cleanstack upgrade --done`.
    changes: Vec<LayoutChange>,
}

#[derive(Serialize, JsonSchema)]
struct LayoutChange {
    layout: u32,
    notes: &'static str,
}

#[tool_router]
impl Server {
    /// What a cleanstack project holds: its framework, stack, generator capabilities, layout,
    /// bounded contexts, aggregates with their fields, and published events with who consumes
    /// them. Call it before generating.
    #[tool(annotations(read_only_hint = true, open_world_hint = false))]
    fn describe_project(&self, Parameters(call): Parameters<OnProject>) -> Reply<describe::Project> {
        describe::project(&project_root(call.root.as_deref())?).map(Json)
    }

    /// Create a project with the foundation and the `identity` context (users, roles, sign-in), in a
    /// new or empty directory. When the client is already in the empty directory meant for the
    /// project, give the name `.` to create it right there instead of in a directory inside it.
    #[tool(annotations(read_only_hint = false, destructive_hint = false, open_world_hint = false))]
    fn new_project(&self, Parameters(call): Parameters<NewProject>) -> Reply<Outcome> {
        let parent = from_base(call.parent.as_deref())?;
        if !parent.is_dir() {
            return Err(format!("`{}` is not a directory", parent.display()));
        }
        new::project(&parent, &call.name, call.api, &call.framework).map(Json)
    }

    /// Generate the whole CRUD of an aggregate, from the domain to `/api/<aggregates>`, and its pages
    /// with `inertia` where they exist (Laravel for Rust full-stack): `aggregate` and `resource`
    /// in one go. The usual way to add an aggregate.
    #[tool(annotations(read_only_hint = false, destructive_hint = false, open_world_hint = false))]
    fn scaffold(&self, Parameters(call): Parameters<Call<ScaffoldArgs>>) -> Reply<Outcome> {
        call.generate(Generate::Scaffold)
    }

    /// Generate only the core of an aggregate: domain, use cases, adapters and migration. Creates
    /// the context when it is missing.
    #[tool(annotations(read_only_hint = false, destructive_hint = false, open_world_hint = false))]
    fn aggregate(&self, Parameters(call): Parameters<Call<AggregateArgs>>) -> Reply<Outcome> {
        call.generate(Generate::Aggregate)
    }

    /// Generate the `/api` resource of an aggregate made by `aggregate`: handlers, routes, OpenAPI
    /// and a feature test.
    #[tool(annotations(read_only_hint = false, destructive_hint = false, open_world_hint = false))]
    fn resource(&self, Parameters(call): Parameters<Call<ResourceArgs>>) -> Reply<Outcome> {
        call.generate(Generate::Resource)
    }

    /// Generate a bounded context without aggregates yet.
    #[tool(annotations(read_only_hint = false, destructive_hint = false, open_world_hint = false))]
    fn context(&self, Parameters(call): Parameters<Call<ContextArgs>>) -> Reply<Outcome> {
        call.generate(Generate::Context)
    }

    /// Generate a use case skeleton (a command in the unit of work, or a query) in an existing
    /// context.
    #[tool(annotations(read_only_hint = false, destructive_hint = false, open_world_hint = false))]
    fn use_case(&self, Parameters(call): Parameters<Call<UseCaseArgs>>) -> Reply<Outcome> {
        call.generate(Generate::UseCase)
    }

    /// Generate a versioned integration event that a context publishes, or its next version.
    #[tool(annotations(read_only_hint = false, destructive_hint = false, open_world_hint = false))]
    fn event(&self, Parameters(call): Parameters<Call<EventArgs>>) -> Reply<Outcome> {
        call.generate(Generate::Event)
    }

    /// Generate a context's reaction to another context's event: its own view of the payload, a job
    /// that runs once per message, and a test.
    #[tool(annotations(read_only_hint = false, destructive_hint = false, open_world_hint = false))]
    fn consumer(&self, Parameters(call): Parameters<Call<ConsumerArgs>>) -> Reply<Outcome> {
        call.generate(Generate::Consumer)
    }

    /// Rewrite the registries the CLI owns (outbox routing, `/api` routes, OpenAPI; on Axum also
    /// the migration list and the queue's consumer jobs) from the folders on disk. Needed only
    /// after adding, renaming or removing files by hand.
    #[tool(annotations(
        read_only_hint = false,
        destructive_hint = false,
        idempotent_hint = true,
        open_world_hint = false
    ))]
    fn sync(&self, Parameters(call): Parameters<Call<NoArguments>>) -> Reply<Outcome> {
        actions::run(None, project_root(call.root.as_deref())?, call.dry_run).map(Json)
    }

    /// What to change by hand to bring a project to the layout this CLI generates, when the
    /// generators refuse an older one.
    #[tool(annotations(read_only_hint = true, open_world_hint = false))]
    fn upgrade_notes(&self, Parameters(call): Parameters<OnProject>) -> Reply<UpgradeNotes> {
        let layout = layout::of(&project_root(call.root.as_deref())?)?;

        Ok(Json(UpgradeNotes {
            layout,
            current_layout: layout::CURRENT,
            changes: layout::changes_since(layout.unwrap_or(1))
                .into_iter()
                .map(|(layout, notes)| LayoutChange { layout, notes })
                .collect(),
        }))
    }
}

#[tool_handler(
    name = "cleanstack",
    instructions = "Creates cleanstack projects (Laravel for Rust by default, or Axum) in a Clean Architecture \
                    and DDD layout, and grows them one bounded context at a time. In a project, call \
                    `describe_project` first — it reports the framework and what the generators can do there — \
                    and read its AGENTS.md. Generators never overwrite code; `dry_run` lists what they would \
                    write. They do not run migrations or tests: follow the `next_steps` of each result."
)]
impl ServerHandler for Server {}

/// `path` from the directory the client works in: Claude Code names it in `CLAUDE_PROJECT_DIR`,
/// and other clients start the server there.
fn from_base(path: Option<&Path>) -> Result<PathBuf, String> {
    let base = match std::env::var_os("CLAUDE_PROJECT_DIR").filter(|directory| !directory.is_empty()) {
        Some(directory) => PathBuf::from(directory),
        None => std::env::current_dir().map_err(|error| error.to_string())?,
    };

    Ok(path.map_or_else(|| base.clone(), |path| base.join(path)))
}

fn project_root(root: Option<&Path>) -> Result<PathBuf, String> {
    let start = from_base(root)?;

    actions::project_root(&start).map_err(|_| {
        format!(
            "there is no cleanstack project at `{}`: pass `root`, or create one with `new_project`",
            start.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    /// The arguments are shared types; this checks that no generator is missing its tool.
    #[test]
    fn every_generator_is_a_tool_with_the_same_arguments() {
        let tools = Server::tool_router().list_all();
        let cli = crate::Cli::command();
        let generate = cli.find_subcommand("generate").unwrap();

        for command in generate.get_subcommands() {
            let name = command.get_name().replace('-', "_");
            let tool = tools
                .iter()
                .find(|tool| tool.name == name)
                .unwrap_or_else(|| panic!("no tool for `{name}`"));
            let properties = tool.input_schema["properties"].as_object().unwrap();

            for argument in command.get_arguments().filter(|argument| argument.get_id() != "help") {
                assert!(
                    properties.contains_key(argument.get_id().as_str()),
                    "`{name}` lacks `{}`",
                    argument.get_id()
                );
            }
            assert!(properties.contains_key("root") && properties.contains_key("dry_run"));
        }
    }
}
