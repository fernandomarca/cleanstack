//! What a project holds, for `describe_project` (ADR 0007). It reads the source as text, so it works
//! on a project that does not compile, and it lists what it does not recognize instead of leaving
//! it out.

use std::path::{Path, PathBuf};

use heck::ToSnakeCase;

use crate::fields::{Field, Fields};
use crate::layout::{self, Framework};
use crate::names::Names;
use crate::plan::Plan;

const DOMAIN: &str = "core/domain/src";
const INFRASTRUCTURE: &str = "core/infrastructure/src";

#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct Project {
    /// The project's root directory.
    root: PathBuf,
    /// The framework it is built on (ADR 0008): `laravel-rust` or `axum`. The generators
    /// and `sync` dispatch on it; the core they write is the same.
    framework: &'static str,
    /// `full` (pages and `/api`) or `api` (only `/api`: no `inertia`). An Axum `full`
    /// project still serves only its `/api` until phase 3: see `capabilities`.
    stack: &'static str,
    /// What the generators can do in this project today: the `/api` generators and `sync`
    /// on either framework, plus `inertia` (pages) only where they exist.
    capabilities: Vec<&'static str>,
    /// The layout of its generated code; null when the project does not record one.
    layout: Option<u32>,
    /// The layout this CLI generates. Generators refuse an older one: see `upgrade_notes`.
    current_layout: u32,
    contexts: Vec<Context>,
}

#[derive(serde::Serialize, schemars::JsonSchema)]
struct Context {
    name: String,
    aggregates: Vec<Aggregate>,
    /// The integration events it publishes for other contexts.
    events: Vec<Event>,
    /// Domain files where no aggregate was recognized: value objects, or an aggregate written in
    /// another shape. Read them before concluding that something does not exist.
    other_files: Vec<String>,
}

#[derive(serde::Serialize, schemars::JsonSchema)]
struct Aggregate {
    name: String,
    /// Its fields, as the generators take them (`due_on:date?`). Null when it was written by hand in
    /// a shape the CLI does not read: see `file`.
    fields: Option<Vec<String>>,
    file: String,
}

#[derive(serde::Serialize, schemars::JsonSchema)]
struct Event {
    /// `<context>.<event>`, as `consumer` takes it in `on`.
    r#type: String,
    version: u32,
    /// The contexts that react to it.
    consumers: Vec<String>,
}

pub fn project(root: &Path) -> Result<Project, String> {
    let plan = Plan::new(root.to_path_buf());
    let names: Vec<String> = plan
        .directories(DOMAIN)
        .into_iter()
        .filter(|directory| directory != "shared")
        .collect();

    let consumers: Vec<(&String, String)> = names
        .iter()
        .map(|context| Ok((context, consumer_code(&plan, context)?)))
        .collect::<Result<_, String>>()?;
    let contexts = names
        .iter()
        .map(|context| describe(&plan, context, &consumers))
        .collect::<Result<_, String>>()?;

    let framework = Framework::of(root);
    let mut capabilities = vec![
        "context",
        "aggregate",
        "scaffold",
        "resource",
        "use_case",
        "event",
        "consumer",
        "sync",
    ];
    if framework.has_pages(root) {
        capabilities.push("inertia");
    }

    Ok(Project {
        root: root.to_path_buf(),
        framework: framework.name(),
        stack: if layout::is_api(root) { "api" } else { "full" },
        capabilities,
        layout: layout::of(root)?,
        current_layout: layout::CURRENT,
        contexts,
    })
}

fn describe(plan: &Plan, context: &str, consumers: &[(&String, String)]) -> Result<Context, String> {
    let mut aggregates = Vec::new();
    let mut other_files = Vec::new();

    for file in rust_files(plan, &format!("{DOMAIN}/{context}")) {
        let source = plan.read(&file)?;
        let found = aggregate_names(&source);
        let declares_types = source.contains("pub struct ") || source.contains("pub enum ");
        if found.is_empty() && (declares_types || !file.ends_with("/mod.rs")) {
            other_files.push(file.clone());
        }
        aggregates.extend(found.into_iter().map(|name| {
            Aggregate {
                fields: Names::new(&name.to_snake_case(), context, None)
                    .and_then(|names| Fields::from_domain(&source, &names))
                    .ok()
                    .map(|fields| fields.iter().map(Field::argument).collect()),
                name,
                file: file.clone(),
            }
        }));
    }

    let integration = format!("{INFRASTRUCTURE}/{context}/integration.rs");
    let events = if plan.exists(&integration) {
        published(&plan.read(&integration)?)
    } else {
        Vec::new()
    };

    Ok(Context {
        name: context.to_owned(),
        aggregates,
        events: events
            .into_iter()
            .map(|(r#type, version)| {
                let followed = format!("\"{type}\",{version})");
                Event {
                    consumers: consumers
                        .iter()
                        .filter(|(_, code)| code.contains(&followed))
                        .map(|(context, _)| (*context).clone())
                        .collect(),
                    r#type,
                    version,
                }
            })
            .collect(),
        other_files,
    })
}

/// Every struct `X` with its `XId` in the same file.
fn aggregate_names(source: &str) -> Vec<String> {
    let structs: Vec<&str> = source
        .lines()
        .filter_map(|line| line.strip_prefix("pub struct "))
        .filter_map(|rest| rest.split(|character: char| !character.is_alphanumeric()).next())
        .collect();

    structs
        .iter()
        .filter(|name| structs.iter().any(|other| other.strip_suffix("Id") == Some(name)))
        .map(|name| (*name).to_owned())
        .collect()
}

/// The `(type, version)` of every event in an `integration.rs`.
fn published(source: &str) -> Vec<(String, u32)> {
    source
        .split("const TYPE:")
        .skip(1)
        .filter_map(|rest| {
            let event_type = rest.split('"').nth(1)?.to_owned();
            let (_, version) = rest.split_once("const VERSION:")?;
            let (_, version) = version.split_once('=')?;
            let (version, _) = version.split_once(';')?;
            Some((event_type, version.trim().parse().ok()?))
        })
        .collect()
}

/// The context's reactions to other contexts' events, without whitespace, so a match on
/// `("<type>", <version>)` survives any line break.
fn consumer_code(plan: &Plan, context: &str) -> Result<String, String> {
    let folder = format!("{INFRASTRUCTURE}/{context}");
    let mut files = rust_files(plan, &format!("{folder}/consumers"));
    files.extend(Some(format!("{folder}/consumers.rs")).filter(|file| plan.exists(file)));

    let mut code = String::new();
    for file in files {
        code.extend(plan.read(&file)?.split_whitespace());
    }
    Ok(code)
}

fn rust_files(plan: &Plan, directory: &str) -> Vec<String> {
    let mut files: Vec<String> = plan
        .files(directory)
        .into_iter()
        .filter(|file| file.ends_with(".rs"))
        .map(|file| format!("{directory}/{file}"))
        .collect();
    for child in plan.directories(directory) {
        files.extend(rust_files(plan, &format!("{directory}/{child}")));
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_aggregate_is_a_struct_beside_its_id() {
        let source = "pub struct OrderId(Uuid);\npub struct CustomerId(Uuid);\npub struct OrderLine {\n}\n\
                      pub struct Order {\n}\n";

        assert_eq!(aggregate_names(source), ["Order"]);
        assert!(aggregate_names("pub struct Money {\n}\n").is_empty());
    }

    #[test]
    fn events_are_read_with_their_versions() {
        let source = "    const TYPE: &'static str = \"billing.paid\";\n    const VERSION: i32 = 1;\n\
                      const TYPE: &'static str =\n        \"billing.paid\";\n    const VERSION: i32 = 2;\n";

        assert_eq!(
            published(source),
            [("billing.paid".to_owned(), 1), ("billing.paid".to_owned(), 2)]
        );
    }
}
