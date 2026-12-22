//! The generators. Each only adds to a [`Plan`]; nothing is written until every step succeeded.
//! They create files and declare modules; the wiring that lists every context or resource lives
//! in the registries that `sync` rewrites afterwards.
//!
//! The core they write (domain and application) is one shared stub set; the infrastructure
//! and HTTP edge come from the project's framework (ADR 0008), chosen by [`Stubs::of`]. The
//! names, fields and plan are the same either way: only the stubs and a few spellings
//! (adapter names, the migration's home, how a publisher is built) differ.

use heck::ToUpperCamelCase;

use crate::docs;
use crate::fields::Fields;
use crate::layout::Framework;
use crate::names::Names;
use crate::plan::Plan;

const DOMAIN_AGGREGATE: &str = include_str!("../templates/core/domain_aggregate.stub");
const APPLICATION_CREATE: &str = include_str!("../templates/core/application_create.stub");
const APPLICATION_PORT: &str = include_str!("../templates/core/application_port.stub");
const APPLICATION_GET: &str = include_str!("../templates/core/application_get.stub");
const APPLICATION_LIST: &str = include_str!("../templates/core/application_list.stub");
const APPLICATION_UPDATE: &str = include_str!("../templates/core/application_update.stub");
const APPLICATION_DELETE: &str = include_str!("../templates/core/application_delete.stub");
const APPLICATION_FAKES: &str = include_str!("../templates/core/application_fakes.stub");
const USE_CASE_COMMAND: &str = include_str!("../templates/core/use_case_command.stub");
const USE_CASE_QUERY: &str = include_str!("../templates/core/use_case_query.stub");

/// One framework's stubs for the layers it owns: `cli/templates/<framework>/*.stub`.
struct Stubs {
    infrastructure_aggregate: &'static str,
    infrastructure_outbox: &'static str,
    integration_aggregate: &'static str,
    integration_event: &'static str,
    delivery: &'static str,
    consumer: &'static str,
    consumer_test: &'static str,
    migration: &'static str,
    composition: &'static str,
    composition_command: &'static str,
    composition_query: &'static str,
    http_unit: &'static str,
    http_handlers: &'static str,
    http_routes: &'static str,
    http_openapi: &'static str,
    feature_test: &'static str,
    web_unit: &'static str,
    web_handlers: &'static str,
    web_routes: &'static str,
    pages_test: &'static str,
    /// How its adapters are named: `Laravel<Aggregate>Repository`, `SeaOrm<Aggregate>Repository`.
    adapter_prefix: &'static str,
}

impl Stubs {
    fn of(framework: Framework) -> Self {
        match framework {
            Framework::LaravelRust => Self {
                infrastructure_aggregate: include_str!("../templates/laravel-rust/infrastructure_aggregate.stub"),
                infrastructure_outbox: include_str!("../templates/laravel-rust/infrastructure_outbox.stub"),
                integration_aggregate: include_str!("../templates/laravel-rust/integration_aggregate.stub"),
                integration_event: include_str!("../templates/laravel-rust/integration_event.stub"),
                delivery: include_str!("../templates/laravel-rust/delivery.stub"),
                consumer: include_str!("../templates/laravel-rust/consumer.stub"),
                consumer_test: include_str!("../templates/laravel-rust/consumer_test.stub"),
                migration: include_str!("../templates/laravel-rust/migration.stub"),
                composition: include_str!("../templates/laravel-rust/composition.stub"),
                composition_command: include_str!("../templates/laravel-rust/composition_command.stub"),
                composition_query: include_str!("../templates/laravel-rust/composition_query.stub"),
                http_unit: include_str!("../templates/laravel-rust/http_unit.stub"),
                http_handlers: include_str!("../templates/laravel-rust/http_handlers.stub"),
                http_routes: include_str!("../templates/laravel-rust/http_routes.stub"),
                http_openapi: include_str!("../templates/laravel-rust/http_openapi.stub"),
                feature_test: include_str!("../templates/laravel-rust/feature_test.stub"),
                web_unit: include_str!("../templates/laravel-rust/web_unit.stub"),
                web_handlers: include_str!("../templates/laravel-rust/web_handlers.stub"),
                web_routes: include_str!("../templates/laravel-rust/web_routes.stub"),
                pages_test: include_str!("../templates/laravel-rust/pages_test.stub"),
                adapter_prefix: "Laravel",
            },
            Framework::Axum => Self {
                infrastructure_aggregate: include_str!("../templates/axum/infrastructure_aggregate.stub"),
                infrastructure_outbox: include_str!("../templates/axum/infrastructure_outbox.stub"),
                integration_aggregate: include_str!("../templates/axum/integration_aggregate.stub"),
                integration_event: include_str!("../templates/axum/integration_event.stub"),
                delivery: include_str!("../templates/axum/delivery.stub"),
                consumer: include_str!("../templates/axum/consumer.stub"),
                consumer_test: include_str!("../templates/axum/consumer_test.stub"),
                migration: include_str!("../templates/axum/migration.stub"),
                composition: include_str!("../templates/axum/composition.stub"),
                composition_command: include_str!("../templates/axum/composition_command.stub"),
                composition_query: include_str!("../templates/axum/composition_query.stub"),
                http_unit: include_str!("../templates/axum/http_unit.stub"),
                http_handlers: include_str!("../templates/axum/http_handlers.stub"),
                http_routes: include_str!("../templates/axum/http_routes.stub"),
                http_openapi: include_str!("../templates/axum/http_openapi.stub"),
                feature_test: include_str!("../templates/axum/feature_test.stub"),
                web_unit: include_str!("../templates/axum/web_unit.stub"),
                web_handlers: include_str!("../templates/axum/web_handlers.stub"),
                web_routes: include_str!("../templates/axum/web_routes.stub"),
                pages_test: include_str!("../templates/axum/pages_test.stub"),
                adapter_prefix: "SeaOrm",
            },
        }
    }
}

/// The generated React pages, one shared stub set for both frameworks: the
/// props the two web units render are the same.
const PAGE_INDEX: &str = include_str!("../templates/core/page_index.stub");
const PAGE_CREATE: &str = include_str!("../templates/core/page_create.stub");
const PAGE_EDIT: &str = include_str!("../templates/core/page_edit.stub");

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

    let stubs = Stubs::of(plan.framework());
    let prefix = stubs.adapter_prefix;
    // The publisher's type, and how the composition builds one: a unit struct on Laravel
    // for Rust, built from the database handle on Axum.
    let (adapters, publisher, publisher_new, exports) = match events {
        Events::Outbox => (
            fields.render(names, stubs.infrastructure_aggregate) + &names.render(stubs.infrastructure_outbox),
            format!("infrastructure::{context}::Outbox{pascal}Events"),
            match plan.framework() {
                Framework::LaravelRust => format!("infrastructure::{context}::Outbox{pascal}Events"),
                Framework::Axum => {
                    format!("infrastructure::{context}::Outbox{pascal}Events::new(db.clone())")
                }
            },
            format!("{pascal}Model, {prefix}{pascal}Queries, {prefix}{pascal}Repository, Outbox{pascal}Events"),
        ),
        Events::None => (
            fields.render(names, stubs.infrastructure_aggregate),
            "infrastructure::shared::DiscardEvents".to_owned(),
            "infrastructure::shared::DiscardEvents".to_owned(),
            format!("{pascal}Model, {prefix}{pascal}Queries, {prefix}{pascal}Repository"),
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
            &names.render(stubs.integration_aggregate),
        )?;
        if !declared {
            plan.append(&format!("{infrastructure}/mod.rs"), "", "pub mod integration;\n")?;
        }

        for change in ["created", "updated", "removed"] {
            docs::event(plan, &format!("{context}.{aggregate}_{change}"), 1, "`id`")?;
        }

        if !plan.exists(&format!("{infrastructure}/delivery.rs")) {
            plan.create(
                &format!("{infrastructure}/delivery.rs"),
                names.render(Stubs::of(plan.framework()).delivery),
            )?;
            plan.append(
                &format!("{infrastructure}/mod.rs"),
                "",
                "mod delivery;\n\npub(crate) use delivery::deliver;\n",
            )?;
        }
    }

    // Migrations are named after the current UTC time, so they run in creation order:
    // Laravel's `database/migrations/`, or a module of the `migration` crate on Axum,
    // which `sync` then lists in its `lib.rs`.
    let now = jiff::Timestamp::now();
    let migration = match plan.framework() {
        Framework::LaravelRust => {
            format!(
                "database/migrations/{}_create_{table}_table.rs",
                now.strftime("%Y_%m_%d_%H%M%S")
            )
        }
        Framework::Axum => {
            format!(
                "migration/src/m{}_create_{table}_table.rs",
                now.strftime("%Y%m%d_%H%M%S")
            )
        }
    };
    plan.create(&migration, fields.render(names, stubs.migration))?;

    plan.append(
        &format!("src/use_cases/{context}.rs"),
        "",
        &names
            .render(stubs.composition)
            .replace("{{publisher_new}}", &publisher_new)
            .replace("{{publisher}}", &publisher),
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

    let stubs = Stubs::of(plan.framework());
    let (template, composition, input) = if query {
        (USE_CASE_QUERY, stubs.composition_query, "Query")
    } else {
        (USE_CASE_COMMAND, stubs.composition_command, "Command")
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
/// a `web/` unit with the page handlers and routes, the React pages and their test, on either
/// framework (`actions` refuses it in an API-only project before anything is planned).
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

    let stubs = Stubs::of(plan.framework());
    let api: Vec<String> = std::iter::once("api".to_owned()).chain(path.iter().cloned()).collect();
    let folder = format!("src/http/handlers/{}", api.join("/"));
    for (file, template) in [
        ("mod.rs", stubs.http_unit),
        ("handlers.rs", stubs.http_handlers),
        ("routes.rs", stubs.http_routes),
        ("openapi.rs", stubs.http_openapi),
    ] {
        plan.create(&format!("{folder}/{file}"), render(template))?;
    }
    // Declared here too, so it compiles even inside a context that wires its own resources...
    crate::sync::declare_unit(plan, &api)?;
    plan.create(&format!("tests/{plural}.rs"), render(stubs.feature_test))?;

    if !inertia {
        return Ok(());
    }

    let web: Vec<String> = std::iter::once("web".to_owned()).chain(path.iter().cloned()).collect();
    let folder = format!("src/http/handlers/{}", web.join("/"));
    for (file, template) in [
        ("mod.rs", stubs.web_unit),
        ("handlers.rs", stubs.web_handlers),
        ("routes.rs", stubs.web_routes),
    ] {
        plan.create(&format!("{folder}/{file}"), render(template))?;
    }
    crate::sync::declare_unit(plan, &web)?;
    for (file, template) in [("Index", PAGE_INDEX), ("Create", PAGE_CREATE), ("Edit", PAGE_EDIT)] {
        plan.create(&format!("resources/js/pages/{page}/{file}.tsx"), render(template))?;
    }
    plan.create(&format!("tests/{plural}_pages.rs"), render(stubs.pages_test))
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
            .render(Stubs::of(plan.framework()).integration_event)
            .replace("{{Event}}", pascal)
            .replace("{{event}}", event)
            .replace("{{version}}", &version.to_string()),
    )?;
    if !declared {
        plan.append(&format!("{infrastructure}/mod.rs"), "", "pub mod integration;\n")?;
    }

    if !plan.exists(&format!("{infrastructure}/delivery.rs")) {
        plan.create(
            &format!("{infrastructure}/delivery.rs"),
            names.render(Stubs::of(plan.framework()).delivery),
        )?;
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
            .replace("{{Variant}}", &format!("{}{job_type}", context.to_upper_camel_case()))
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
    let stubs = Stubs::of(plan.framework());
    plan.create(&format!("{infrastructure}/consumers/{file}.rs"), render(stubs.consumer))?;
    plan.create(&format!("tests/{context}_{job}.rs"), render(stubs.consumer_test))?;
    docs::reaction(plan, source, version, &format!("`{job_type}` ({context})"))?;

    Ok(job_type)
}

fn require(plan: &Plan, file: &str, message: impl FnOnce() -> String) -> Result<(), String> {
    if plan.exists(file) { Ok(()) } else { Err(message()) }
}
