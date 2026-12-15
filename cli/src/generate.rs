//! The generators. Each only adds to a [`Plan`]; nothing is written until every step succeeded.
//! They create files and declare modules; the wiring that lists every context or resource lives
//! in the registries that `sync` rewrites afterwards.

use heck::ToUpperCamelCase;

use crate::docs;
use crate::fields::Fields;
use crate::names::Names;
use crate::plan::Plan;

const DOMAIN_AGGREGATE: &str = include_str!("../templates/core/domain_aggregate.stub");
const APPLICATION_CREATE: &str = include_str!("../templates/core/application_create.stub");
const APPLICATION_PORT: &str = include_str!("../templates/core/application_port.stub");
const INFRASTRUCTURE_AGGREGATE: &str = include_str!("../templates/laravel-rust/infrastructure_aggregate.stub");
const MIGRATION: &str = include_str!("../templates/laravel-rust/migration.stub");
const COMPOSITION: &str = include_str!("../templates/laravel-rust/composition.stub");
const APPLICATION_GET: &str = include_str!("../templates/core/application_get.stub");
const APPLICATION_LIST: &str = include_str!("../templates/core/application_list.stub");
const APPLICATION_UPDATE: &str = include_str!("../templates/core/application_update.stub");
const APPLICATION_DELETE: &str = include_str!("../templates/core/application_delete.stub");
const APPLICATION_FAKES: &str = include_str!("../templates/core/application_fakes.stub");
const INTEGRATION_AGGREGATE: &str = include_str!("../templates/laravel-rust/integration_aggregate.stub");
const INTEGRATION_EVENT: &str = include_str!("../templates/laravel-rust/integration_event.stub");
const CONSUMER: &str = include_str!("../templates/laravel-rust/consumer.stub");
const CONSUMER_TEST: &str = include_str!("../templates/laravel-rust/consumer_test.stub");
const HTTP_UNIT: &str = include_str!("../templates/laravel-rust/http_unit.stub");
const HTTP_HANDLERS: &str = include_str!("../templates/laravel-rust/http_handlers.stub");
const HTTP_ROUTES: &str = include_str!("../templates/laravel-rust/http_routes.stub");
const HTTP_OPENAPI: &str = include_str!("../templates/laravel-rust/http_openapi.stub");
const WEB_UNIT: &str = include_str!("../templates/laravel-rust/web_unit.stub");
const WEB_HANDLERS: &str = include_str!("../templates/laravel-rust/web_handlers.stub");
const WEB_ROUTES: &str = include_str!("../templates/laravel-rust/web_routes.stub");
const PAGE_INDEX: &str = include_str!("../templates/laravel-rust/page_index.stub");
const PAGE_CREATE: &str = include_str!("../templates/laravel-rust/page_create.stub");
const PAGE_EDIT: &str = include_str!("../templates/laravel-rust/page_edit.stub");
const PAGES_TEST: &str = include_str!("../templates/laravel-rust/pages_test.stub");
const DELIVERY: &str = include_str!("../templates/laravel-rust/delivery.stub");
const INFRASTRUCTURE_OUTBOX: &str = include_str!("../templates/laravel-rust/infrastructure_outbox.stub");
const FEATURE_TEST: &str = include_str!("../templates/laravel-rust/feature_test.stub");
const USE_CASE_COMMAND: &str = include_str!("../templates/core/use_case_command.stub");
const USE_CASE_QUERY: &str = include_str!("../templates/core/use_case_query.stub");
const COMPOSITION_COMMAND: &str = include_str!("../templates/laravel-rust/composition_command.stub");
const COMPOSITION_QUERY: &str = include_str!("../templates/laravel-rust/composition_query.stub");

const CORE_CRATES: [&str; 3] = ["domain", "application", "infrastructure"];

/// Where an aggregate's events go.
#[derive(Clone, Copy, Default, PartialEq, Eq, clap::ValueEnum)]
#[cfg_attr(
    feature = "mcp",
    derive(serde::Deserialize, schemars::JsonSchema),
    serde(rename_all = "snake_case")
)]
pub enum Events {
    /// A versioned integration event in the transactional outbox, delivered after the commit.
    #[default]
    Outbox,
    /// Nowhere yet (`DiscardEvents`); switch the composition to an outbox publisher later.
    None,
}

/// A bounded context: a module in each core crate, declared in its `lib.rs`, and its own
/// composition module in `src/use_cases/`.
pub fn context(plan: &mut Plan, names: &Names) -> Result<(), String> {
    let Names {
        context,
        context_pascal,
        ..
    } = names;

    if plan.exists(&format!("core/domain/src/{context}/mod.rs")) {
        return Err(format!("the `{context}` context already exists; nothing was written"));
    }

    plan.create(
        &format!("core/domain/src/{context}/mod.rs"),
        format!("//! {context_pascal}: describe this bounded context here.\n"),
    )?;
    plan.create(
        &format!("core/application/src/{context}/mod.rs"),
        format!("//! {context_pascal} use cases.\n\npub mod ports;\n"),
    )?;
    plan.create(
        &format!("core/application/src/{context}/ports.rs"),
        format!("//! Ports of the {context} context.\n"),
    )?;
    plan.create(
        &format!("core/infrastructure/src/{context}/mod.rs"),
        format!("//! {context_pascal} adapters.\n"),
    )?;
    plan.create(
        &format!("src/use_cases/{context}.rs"),
        format!("//! Composition of the {context} context's use cases.\n"),
    )?;

    for krate in CORE_CRATES {
        plan.declare(&format!("core/{krate}/src/lib.rs"), &format!("pub mod {context};"))?;
    }
    plan.declare("src/use_cases/mod.rs", &format!("pub mod {context};"))?;
    docs::context(plan, names)
}

/// An aggregate in every layer with its whole CRUD: create, get, list, update and delete use cases
/// (with a shared in-memory fake for their tests), its repository and queries, its migration and
/// its composition. Creates the context first when it is missing. With `Events::Outbox`, also its
/// versioned integration events, its outbox publisher, and the context's `delivery.rs` the first
/// time.
pub fn aggregate(plan: &mut Plan, names: &Names, fields: &Fields, events: Events) -> Result<(), String> {
    let Names {
        aggregate,
        pascal,
        plural,
        pascal_plural,
        context,
        context_pascal,
        table,
        ..
    } = names;

    if !plan.exists(&format!("core/domain/src/{context}/mod.rs")) {
        self::context(plan, names)?;
    }

    let domain = format!("core/domain/src/{context}");
    let application = format!("core/application/src/{context}");
    let infrastructure = format!("core/infrastructure/src/{context}");

    plan.create(
        &format!("{domain}/{aggregate}.rs"),
        fields.render(names, DOMAIN_AGGREGATE),
    )?;
    if fields.has_dates() {
        plan.depend("core/domain/Cargo.toml", "jiff.workspace = true")?;
    }
    docs::term(plan, names, pascal, &format!("domain::{context}::{pascal}"))?;
    plan.append(
        &format!("{domain}/mod.rs"),
        "",
        &fields.render(
            names,
            &format!("mod {aggregate};\n\npub use {aggregate}::{{{pascal}, {pascal}Details, {pascal}Error, {pascal}Event, {pascal}Id{{{{vo_imports}}}}}};\n"),
        ),
    )?;

    for (file, template) in [
        (format!("create_{aggregate}.rs"), APPLICATION_CREATE),
        (format!("get_{aggregate}.rs"), APPLICATION_GET),
        (format!("list_{plural}.rs"), APPLICATION_LIST),
        (format!("update_{aggregate}.rs"), APPLICATION_UPDATE),
        (format!("delete_{aggregate}.rs"), APPLICATION_DELETE),
        (format!("{aggregate}_fakes.rs"), APPLICATION_FAKES),
    ] {
        plan.create(&format!("{application}/{file}"), fields.render(names, template))?;
    }
    plan.append(&format!("{application}/ports.rs"), "", &names.render(APPLICATION_PORT))?;
    plan.append(
        &format!("{application}/mod.rs"),
        "",
        &format!(
            "mod create_{aggregate};\nmod delete_{aggregate};\nmod get_{aggregate};\nmod list_{plural};\nmod update_{aggregate};\n\
             #[cfg(test)]\nmod {aggregate}_fakes;\n\n\
             pub use create_{aggregate}::{{Create{pascal}, Create{pascal}Command, {pascal}Output}};\n\
             pub use delete_{aggregate}::{{Delete{pascal}, Delete{pascal}Command, Delete{pascal}Output}};\n\
             pub use get_{aggregate}::{{Get{pascal}, Get{pascal}Query}};\n\
             pub use list_{plural}::{{List{pascal_plural}, List{pascal_plural}Query}};\n\
             pub use update_{aggregate}::{{Update{pascal}, Update{pascal}Command}};\n"
        ),
    )?;

    let (adapters, publisher, exports) = match events {
        Events::Outbox => (
            fields.render(names, INFRASTRUCTURE_AGGREGATE) + &names.render(INFRASTRUCTURE_OUTBOX),
            format!("infrastructure::{context}::Outbox{pascal}Events"),
            format!("{pascal}Model, Laravel{pascal}Queries, Laravel{pascal}Repository, Outbox{pascal}Events"),
        ),
        Events::None => (
            fields.render(names, INFRASTRUCTURE_AGGREGATE),
            "infrastructure::shared::DiscardEvents".to_owned(),
            format!("{pascal}Model, Laravel{pascal}Queries, Laravel{pascal}Repository"),
        ),
    };
    plan.create(&format!("{infrastructure}/{aggregate}.rs"), adapters)?;
    plan.append(
        &format!("{infrastructure}/mod.rs"),
        "",
        &format!("mod {aggregate};\n\npub use {aggregate}::{{{exports}}};\n"),
    )?;

    if events == Events::Outbox {
        let integration = format!("{infrastructure}/integration.rs");
        let declared = plan.exists(&integration);
        plan.append(
            &integration,
            &format!("//! {context_pascal}'s published language: the events other contexts and systems may consume.\n"),
            &names.render(INTEGRATION_AGGREGATE),
        )?;
        if !declared {
            plan.append(&format!("{infrastructure}/mod.rs"), "", "pub mod integration;\n")?;
        }

        for change in ["created", "updated", "removed"] {
            docs::event(plan, &format!("{context}.{aggregate}_{change}"), 1, "`id`")?;
        }

        if !plan.exists(&format!("{infrastructure}/delivery.rs")) {
            plan.create(&format!("{infrastructure}/delivery.rs"), names.render(DELIVERY))?;
            plan.append(
                &format!("{infrastructure}/mod.rs"),
                "",
                "mod delivery;\n\npub(crate) use delivery::deliver;\n",
            )?;
        }
    }

    // Laravel names migrations after the current UTC time, so they run in creation order...
    let stamp = jiff::Timestamp::now().strftime("%Y_%m_%d_%H%M%S");
    plan.create(
        &format!("database/migrations/{stamp}_create_{table}_table.rs"),
        fields.render(names, MIGRATION),
    )?;

    plan.append(
        &format!("src/use_cases/{context}.rs"),
        "",
        &names.render(COMPOSITION).replace("{{publisher}}", &publisher),
    )
}

/// An aggregate and its `/api` resource in one go: the whole stack, from the domain to the
/// feature test.
pub fn scaffold(
    plan: &mut Plan,
    names: &Names,
    fields: &Fields,
    events: Events,
    flat: bool,
    inertia: bool,
) -> Result<(), String> {
    aggregate(plan, names, fields, events)?;
    resource(plan, names, Some(fields), flat, inertia)
}

/// A use case skeleton in an existing context: a command run inside the unit of work, or a query
/// with `query` set, plus its composition function.
pub fn use_case(plan: &mut Plan, names: &Names, query: bool) -> Result<(), String> {
    let Names {
        aggregate: action,
        pascal,
        context,
        ..
    } = names;

    require(plan, &format!("core/domain/src/{context}/mod.rs"), || {
        format!("the `{context}` context does not exist; run `cleanstack g context {context}` first")
    })?;

    let (template, composition, input) = if query {
        (USE_CASE_QUERY, COMPOSITION_QUERY, "Query")
    } else {
        (USE_CASE_COMMAND, COMPOSITION_COMMAND, "Command")
    };

    plan.create(
        &format!("core/application/src/{context}/{action}.rs"),
        names.render(template),
    )?;
    plan.append(
        &format!("core/application/src/{context}/mod.rs"),
        "",
        &format!("mod {action};\n\npub use {action}::{{{pascal}, {pascal}{input}, {pascal}Output}};\n"),
    )?;
    plan.append(&format!("src/use_cases/{context}.rs"), "", &names.render(composition))?;
    docs::term(
        plan,
        names,
        &names.render("{{Human}}"),
        &format!("application::{context}::{pascal}"),
    )
}

/// The `/api` resource of an aggregate made by `aggregate`: a unit folder with `index`, `store`,
/// `show`, `update` and `destroy` handlers, their `routes.rs` and their `openapi.rs`; plus a feature
/// test. The folder is `api/<context>/<resource>/`, or `api/<resource>/` when `flat`. Without
/// `fields`, they are read from the aggregate's `Details` struct. With `inertia`, also its pages:
/// a `web/` unit with the page handlers and routes, the React pages and their test.
pub fn resource(
    plan: &mut Plan,
    names: &Names,
    fields: Option<&Fields>,
    flat: bool,
    inertia: bool,
) -> Result<(), String> {
    let Names {
        aggregate,
        plural,
        context,
        ..
    } = names;

    require(
        plan,
        &format!("core/application/src/{context}/update_{aggregate}.rs"),
        || {
            format!(
                "`{aggregate}` has no CRUD use cases in `{context}`; run `cleanstack g aggregate {aggregate} -c {context}` first"
            )
        },
    )?;
    let fields = match fields {
        Some(fields) => fields.clone(),
        None => {
            let domain = format!("core/domain/src/{context}/{aggregate}.rs");
            Fields::from_domain(&plan.read(&domain)?, names).map_err(|error| {
                format!("{domain}: {error}; list the fields instead, such as `cleanstack g resource {aggregate} -c {context} name:string`")
            })?
        }
    };

    let path: Vec<String> = if flat {
        vec![plural.clone()]
    } else {
        vec![context.clone(), plural.clone()]
    };
    let page = path
        .iter()
        .map(|segment| segment.to_upper_camel_case())
        .collect::<Vec<_>>()
        .join("/");
    let render = |template: &str| {
        fields
            .render(names, template)
            .replace("{{api_path}}", &path.join("::"))
            .replace("{{page}}", &page)
    };

    let api: Vec<String> = std::iter::once("api".to_owned()).chain(path.iter().cloned()).collect();
    let folder = format!("src/http/handlers/{}", api.join("/"));
    for (file, template) in [
        ("mod.rs", HTTP_UNIT),
        ("handlers.rs", HTTP_HANDLERS),
        ("routes.rs", HTTP_ROUTES),
        ("openapi.rs", HTTP_OPENAPI),
    ] {
        plan.create(&format!("{folder}/{file}"), render(template))?;
    }
    // Declared here too, so it compiles even inside a context that wires its own resources...
    crate::sync::declare_unit(plan, &api)?;
    plan.create(&format!("tests/{plural}.rs"), render(FEATURE_TEST))?;

    if !inertia {
        return Ok(());
    }

    let web: Vec<String> = std::iter::once("web".to_owned()).chain(path.iter().cloned()).collect();
    let folder = format!("src/http/handlers/{}", web.join("/"));
    for (file, template) in [
        ("mod.rs", WEB_UNIT),
        ("handlers.rs", WEB_HANDLERS),
        ("routes.rs", WEB_ROUTES),
    ] {
        plan.create(&format!("{folder}/{file}"), render(template))?;
    }
    for (file, template) in [("Index", PAGE_INDEX), ("Create", PAGE_CREATE), ("Edit", PAGE_EDIT)] {
        plan.create(&format!("resources/js/pages/{page}/{file}.tsx"), render(template))?;
    }
    plan.create(&format!("tests/{plural}_pages.rs"), render(PAGES_TEST))
}

/// A versioned integration event appended to the context's `integration.rs`: version 1, or the
/// next version beside the previous one. Gives the context a `delivery.rs` when it has none.
pub fn event(plan: &mut Plan, names: &Names, version: u32) -> Result<(), String> {
    let Names {
        aggregate: event,
        pascal,
        context,
        context_pascal,
        ..
    } = names;
    let infrastructure = format!("core/infrastructure/src/{context}");
    require(plan, &format!("{infrastructure}/mod.rs"), || {
        format!("the `{context}` context does not exist; run `cleanstack g context {context}` first")
    })?;

    let integration = format!("{infrastructure}/integration.rs");
    let existing = plan.read(&integration).unwrap_or_default();
    if existing.contains(&format!("pub struct {pascal}V{version} ")) {
        return Err(format!(
            "`{pascal}V{version}` already exists in `{integration}`; nothing was written"
        ));
    }
    if version > 1 && !existing.contains(&format!("pub struct {pascal}V{} ", version - 1)) {
        return Err(format!(
            "`{pascal}V{}` is not in `{integration}`: versions follow each other",
            version - 1
        ));
    }

    let declared = plan.exists(&integration);
    plan.append(
        &integration,
        &format!("//! {context_pascal}'s published language: the events other contexts and systems may consume.\n"),
        &names
            .render(INTEGRATION_EVENT)
            .replace("{{Event}}", pascal)
            .replace("{{event}}", event)
            .replace("{{version}}", &version.to_string()),
    )?;
    if !declared {
        plan.append(&format!("{infrastructure}/mod.rs"), "", "pub mod integration;\n")?;
    }

    if !plan.exists(&format!("{infrastructure}/delivery.rs")) {
        plan.create(&format!("{infrastructure}/delivery.rs"), names.render(DELIVERY))?;
        plan.append(
            &format!("{infrastructure}/mod.rs"),
            "",
            "mod delivery;\n\npub(crate) use delivery::deliver;\n",
        )?;
    }

    docs::event(plan, &format!("{context}.{event}"), version, "`id`")
}

/// A consumer in `context` of another context's event `source` (`<context>.<event>`): one file in
/// `consumers/` that reads the payload with the consumer's own type and queues an idempotent job,
/// plus a test that the job runs once per message. `sync` wires the folder.
pub fn consumer(plan: &mut Plan, context: &str, source: &str, version: u32) -> Result<String, String> {
    let (source_context, event) = source
        .split_once('.')
        .filter(|(source_context, event)| !source_context.is_empty() && !event.is_empty())
        .ok_or_else(|| {
            format!("`{source}` must name an event as `<context>.<event>`, such as `billing.invoice_paid`")
        })?;
    let names = Names::new(event, context, None)?;
    Names::new(source_context, source_context, None)?;

    let infrastructure = format!("core/infrastructure/src/{context}");
    require(plan, &format!("{infrastructure}/mod.rs"), || {
        format!("the `{context}` context does not exist; run `cleanstack g context {context}` first")
    })?;
    if plan.exists(&format!("{infrastructure}/consumers.rs")) {
        return Err(format!(
            "`{context}` keeps its consumers in `{infrastructure}/consumers.rs`: add the reaction to `{source}` there"
        ));
    }

    let file = format!("{source_context}_{event}");
    let job = format!("on_{file}");
    let job_type = heck::ToUpperCamelCase::to_upper_camel_case(job.as_str());
    let render = |template: &str| {
        names
            .render(template)
            .replace("{{Event}}", &names.pascal)
            .replace("{{event}}", event)
            .replace("{{source_context}}", source_context)
            .replace("{{source}}", source)
            .replace("{{version}}", &version.to_string())
            .replace("{{Job}}", &job_type)
            .replace("{{job}}", &job)
            .replace("{{file}}", &file)
    };

    if !plan.exists(&format!("{infrastructure}/consumers"))
        && plan.files(&format!("{infrastructure}/consumers")).is_empty()
    {
        plan.append(
            &format!("{infrastructure}/mod.rs"),
            "",
            "pub mod consumers;\n\npub(crate) use consumers::consume;\n",
        )?;
    }
    plan.create(&format!("{infrastructure}/consumers/{file}.rs"), render(CONSUMER))?;
    plan.create(&format!("tests/{context}_{job}.rs"), render(CONSUMER_TEST))?;
    docs::reaction(plan, source, version, &format!("`{job_type}` ({context})"))?;

    Ok(job_type)
}

fn require(plan: &Plan, file: &str, message: impl FnOnce() -> String) -> Result<(), String> {
    if plan.exists(file) { Ok(()) } else { Err(message()) }
}
