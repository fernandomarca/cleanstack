use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

/// The few files the generators and `sync` read, as in a real project: no markers anywhere.
fn project() -> TempDir {
    let root = tempfile::tempdir().unwrap();

    for (file, contents) in [
        ("core/domain/src/lib.rs", "pub mod identity;\npub mod shared;\n"),
        ("core/application/src/lib.rs", "pub mod identity;\npub mod ports;\n"),
        (
            "core/domain/Cargo.toml",
            "[package]\nname = \"domain\"\n\n[dependencies]\nuuid.workspace = true\n",
        ),
        (
            "core/infrastructure/src/lib.rs",
            "pub mod identity;\npub mod outbox;\npub mod shared;\n\nmod registry;\n",
        ),
        ("core/infrastructure/src/identity/mod.rs", "mod delivery;\n"),
        (
            "core/infrastructure/src/identity/delivery.rs",
            "pub(crate) async fn deliver() {}\n",
        ),
        ("core/infrastructure/src/outbox/mod.rs", "pub fn relay() {}\n"),
        (
            "core/infrastructure/src/shared/mod.rs",
            "pub struct LaravelUnitOfWork;\n",
        ),
        (
            "src/use_cases/mod.rs",
            "pub mod identity;\n\ntype Transaction = LaravelUnitOfWork;\n",
        ),
        ("src/http/handlers/mod.rs", "pub mod api;\npub mod users;\n"),
        ("src/http/handlers/api/mod.rs", "pub mod identity;\npub mod tokens;\n"),
        ("src/http/handlers/api/identity/mod.rs", "pub mod users;\n"),
        (
            "src/http/handlers/api/identity/users/mod.rs",
            "pub mod handlers;\npub mod openapi;\npub mod routes;\n",
        ),
        (
            "src/http/handlers/api/identity/users/handlers.rs",
            "pub async fn index() {}\n",
        ),
        (
            "src/http/handlers/api/identity/users/routes.rs",
            "pub fn routes(route: &mut Router) {}\n",
        ),
        ("src/http/handlers/api/identity/users/openapi.rs", "pub struct Api;\n"),
    ] {
        write(root.path(), file, contents);
    }
    fs::create_dir_all(root.path().join("database/migrations")).unwrap();

    root
}

fn cleanstack(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_cleanstack"))
        .args(args)
        .arg("--root")
        .arg(root)
        .output()
        .unwrap()
}

fn read(root: &Path, file: &str) -> String {
    fs::read_to_string(root.join(file)).unwrap()
}

fn write(root: &Path, file: &str, contents: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn succeeds(root: &Path, args: &[&str]) -> Output {
    let output = cleanstack(root, args);
    assert!(output.status.success(), "{args:?}: {}", stderr(&output));
    output
}

fn count(root: &Path, file: &str, line: &str) -> usize {
    read(root, file)
        .lines()
        .filter(|existing| existing.trim() == line)
        .count()
}

const OUTBOX_REGISTRY: &str = "core/infrastructure/src/registry.rs";
const HTTP_REGISTRY: &str = "src/http/registry.rs";

#[test]
fn a_context_gets_a_module_in_each_crate_and_a_composition_module() {
    let project = project();
    let root = project.path();

    succeeds(root, &["g", "context", "billing"]);

    assert!(read(root, "core/domain/src/billing/mod.rs").starts_with("//! Billing"));
    assert!(read(root, "core/application/src/billing/mod.rs").contains("pub mod ports;"));
    assert!(root.join("core/infrastructure/src/billing/mod.rs").is_file());
    assert!(read(root, "src/use_cases/billing.rs").starts_with("//! Composition of the billing context"));
    for lib in [
        "core/domain/src/lib.rs",
        "core/application/src/lib.rs",
        "core/infrastructure/src/lib.rs",
        "src/use_cases/mod.rs",
    ] {
        assert_eq!(count(root, lib, "pub mod billing;"), 1, "{lib} declares the context");
    }
    let lib = read(root, "core/infrastructure/src/lib.rs");
    assert!(
        lib.ends_with("pub mod shared;\n\nmod registry;\n") || lib.ends_with("pub mod billing;\n\nmod registry;\n"),
        "the declaration joins the others and leaves the rest of the file alone: {lib}"
    );

    let registry = read(root, OUTBOX_REGISTRY);
    assert!(registry.contains("Some((\"identity\", _)) => crate::identity::deliver(message).await,"));
    assert!(
        !registry.contains("billing"),
        "a context without delivery is not routed"
    );
}

#[test]
fn an_existing_context_is_refused() {
    let project = project();
    succeeds(project.path(), &["g", "context", "billing"]);

    let again = cleanstack(project.path(), &["g", "context", "billing"]);

    assert!(!again.status.success());
    assert!(stderr(&again).contains("already exists"));
}

#[test]
fn an_aggregate_publishes_through_the_outbox_by_default() {
    let project = project();
    let root = project.path();

    let output = succeeds(root, &["generate", "aggregate", "credit_note", "--context", "billing"]);

    assert!(stdout(&output).contains("Generated `credit_note` in the `billing` context."));
    assert!(read(root, "core/domain/src/billing/credit_note.rs").contains("pub struct CreditNote {"));
    assert!(
        read(root, "core/application/src/billing/create_credit_note.rs").contains("pub struct CreateCreditNoteCommand")
    );
    assert!(read(root, "core/application/src/billing/ports.rs").contains("pub trait CreditNoteRepository"));

    for use_case in [
        "create_credit_note.rs",
        "get_credit_note.rs",
        "list_credit_notes.rs",
        "update_credit_note.rs",
        "delete_credit_note.rs",
        "credit_note_fakes.rs",
    ] {
        assert!(
            root.join("core/application/src/billing").join(use_case).is_file(),
            "{use_case} is part of the CRUD"
        );
    }
    let ports = read(root, "core/application/src/billing/ports.rs");
    assert!(
        ports.contains("fn save(") && ports.contains("fn remove(") && ports.contains("pub trait CreditNoteQueries")
    );

    let adapters = read(root, "core/infrastructure/src/billing/credit_note.rs");
    assert!(adapters.contains("#[model(table = \"credit_notes\")]"));
    assert!(adapters.contains("pub struct LaravelCreditNoteQueries;"));
    assert!(adapters.contains("pub struct OutboxCreditNoteEvents;"));
    let integration = read(root, "core/infrastructure/src/billing/integration.rs");
    for event in ["CreditNoteCreatedV1", "CreditNoteUpdatedV1", "CreditNoteRemovedV1"] {
        assert!(
            integration.contains(&format!("pub struct {event} ")),
            "{event} is published"
        );
    }
    assert_eq!(
        count(root, "core/infrastructure/src/billing/mod.rs", "pub mod integration;"),
        1
    );
    assert!(read(root, "core/infrastructure/src/billing/delivery.rs").contains("pub(crate) async fn deliver"));
    let composition = read(root, "src/use_cases/billing.rs");
    for function in [
        "create_credit_note",
        "get_credit_note",
        "list_credit_notes",
        "update_credit_note",
        "delete_credit_note",
    ] {
        assert!(
            composition.contains(&format!("pub fn {function}()")),
            "{function} is composed"
        );
    }
    assert!(composition.contains("infrastructure::billing::OutboxCreditNoteEvents"));
    assert!(
        read(root, OUTBOX_REGISTRY).contains("Some((\"billing\", _)) => crate::billing::deliver(message).await,"),
        "the context's events are routed once it has a delivery"
    );

    let migrations: Vec<_> = fs::read_dir(root.join("database/migrations")).unwrap().collect();
    assert_eq!(migrations.len(), 1);
}

#[test]
fn an_aggregate_may_keep_its_events_out_of_the_outbox() {
    let project = project();
    let root = project.path();

    succeeds(
        root,
        &["g", "aggregate", "invoice", "-c", "billing", "--events", "none"],
    );

    let adapters = read(root, "core/infrastructure/src/billing/invoice.rs");
    assert!(!adapters.contains("IntegrationEvent") && !adapters.contains("OutboxInvoiceEvents"));
    assert!(!root.join("core/infrastructure/src/billing/delivery.rs").exists());
    assert!(!root.join("core/infrastructure/src/billing/integration.rs").exists());
    assert!(read(root, "src/use_cases/billing.rs").contains("infrastructure::shared::DiscardEvents"));
    assert!(!read(root, OUTBOX_REGISTRY).contains("billing"));
}

#[test]
fn a_second_aggregate_joins_the_existing_context() {
    let project = project();
    let root = project.path();
    succeeds(root, &["g", "aggregate", "invoice", "-c", "billing"]);

    succeeds(root, &["g", "aggregate", "credit_note", "-c", "billing"]);

    let module = read(root, "core/domain/src/billing/mod.rs");
    assert!(module.contains("mod invoice;") && module.contains("mod credit_note;"));
    assert_eq!(
        count(root, "core/domain/src/lib.rs", "pub mod billing;"),
        1,
        "declared once"
    );
    assert_eq!(
        count(root, "core/infrastructure/src/billing/mod.rs", "mod delivery;"),
        1
    );
    assert_eq!(
        read(root, OUTBOX_REGISTRY).matches("\"billing\"").count(),
        1,
        "routed once"
    );
}

#[test]
fn an_existing_aggregate_is_never_overwritten() {
    let project = project();
    let root = project.path();
    succeeds(root, &["g", "aggregate", "invoice", "-c", "billing"]);
    let before = read(root, "src/use_cases/billing.rs");

    let again = cleanstack(root, &["g", "aggregate", "invoice", "-c", "billing"]);

    assert!(!again.status.success());
    assert!(stderr(&again).contains("already exists"));
    assert_eq!(read(root, "src/use_cases/billing.rs"), before, "nothing was written");
}

#[test]
fn names_must_be_snake_case_and_not_reserved() {
    let project = project();

    for args in [
        ["g", "aggregate", "CreditNote", "-c", "billing"],
        ["g", "aggregate", "invoice", "-c", "shared"],
        ["g", "aggregate", "invoice_", "-c", "billing"],
    ] {
        let output = cleanstack(project.path(), &args);
        assert!(!output.status.success(), "{args:?}");
        assert!(stderr(&output).contains("snake case"), "{args:?}");
    }
}

#[test]
fn a_dry_run_lists_the_changes_and_writes_nothing() {
    let project = project();
    let root = project.path();

    let output = succeeds(root, &["g", "aggregate", "invoice", "-c", "billing", "--dry-run"]);

    assert!(stdout(&output).contains("would create  core/domain/src/billing/invoice.rs"));
    assert!(stdout(&output).contains("would update  core/domain/src/lib.rs"));
    assert!(stdout(&output).contains("would create  core/infrastructure/src/registry.rs"));
    assert!(!root.join("core/domain/src/billing").exists());
    assert!(!root.join(OUTBOX_REGISTRY).exists());
}

#[test]
fn the_project_root_is_found_from_a_subdirectory() {
    let project = project();
    let root = project.path();

    let output = Command::new(env!("CARGO_BIN_EXE_cleanstack"))
        .args(["g", "context", "billing"])
        .current_dir(root.join("core/domain"))
        .output()
        .unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    assert!(root.join("core/domain/src/billing/mod.rs").is_file());
}

#[test]
fn a_resource_is_a_folder_with_handlers_routes_and_openapi() {
    let project = project();
    let root = project.path();
    succeeds(root, &["g", "aggregate", "credit_note", "-c", "billing"]);

    succeeds(root, &["g", "resource", "credit_note", "-c", "billing"]);

    let unit = "src/http/handlers/api/billing/credit_notes";
    assert!(read(root, &format!("{unit}/handlers.rs")).contains("operation_id = \"credit_notes.store\""));
    let routes = read(root, &format!("{unit}/routes.rs"));
    for route in [
        "route.get(\"/credit-notes\", handlers::index);",
        "route.post(\"/credit-notes\", handlers::store);",
        "route.get(\"/credit-notes/{credit_note}\", handlers::show);",
        "route.put(\"/credit-notes/{credit_note}\", handlers::update);",
        "route.delete(\"/credit-notes/{credit_note}\", handlers::destroy);",
    ] {
        assert!(routes.contains(route), "the unit routes `{route}`");
    }
    assert!(read(root, &format!("{unit}/openapi.rs")).contains("pub struct Api;"));
    for module in ["pub mod handlers;", "pub mod openapi;", "pub mod routes;"] {
        assert_eq!(count(root, &format!("{unit}/mod.rs"), module), 1);
    }

    assert_eq!(count(root, "src/http/handlers/api/mod.rs", "pub mod billing;"), 1);
    assert_eq!(
        count(root, "src/http/handlers/api/billing/mod.rs", "pub mod credit_notes;"),
        1
    );
    let registry = read(root, HTTP_REGISTRY);
    assert!(registry.contains("api::billing::credit_notes::routes::routes(route);"));
    assert!(registry.contains(".merge_from(api::billing::credit_notes::openapi::Api::openapi())"));
    assert!(
        registry.contains("api::identity::users::routes::routes(route);"),
        "existing units stay"
    );
    assert!(
        read(root, "tests/credit_notes.rs")
            .contains("async fn credit_notes_go_through_create_list_show_update_and_delete")
    );
}

#[test]
fn a_second_resource_joins_the_context() {
    let project = project();
    let root = project.path();
    for args in [
        &["g", "aggregate", "invoice", "-c", "billing"][..],
        &["g", "resource", "invoice", "-c", "billing"],
        &["g", "aggregate", "credit_note", "-c", "billing"],
    ] {
        succeeds(root, args);
    }

    succeeds(root, &["g", "resource", "credit_note", "-c", "billing"]);

    assert_eq!(count(root, "src/http/handlers/api/mod.rs", "pub mod billing;"), 1);
    let registry = read(root, HTTP_REGISTRY);
    assert!(registry.contains("api::billing::invoices::routes::routes(route);"));
    assert!(registry.contains("api::billing::credit_notes::routes::routes(route);"));
}

#[test]
fn a_flat_resource_lives_directly_under_api() {
    let project = project();
    let root = project.path();
    succeeds(root, &["g", "aggregate", "invoice", "-c", "billing"]);

    succeeds(root, &["g", "resource", "invoice", "-c", "billing", "--flat"]);

    assert!(root.join("src/http/handlers/api/invoices/routes.rs").is_file());
    assert!(!root.join("src/http/handlers/api/billing").exists());
    assert_eq!(count(root, "src/http/handlers/api/mod.rs", "pub mod invoices;"), 1);
    assert!(read(root, HTTP_REGISTRY).contains("api::invoices::routes::routes(route);"));
}

#[test]
fn a_context_with_its_own_routes_and_openapi_wires_its_resources() {
    let project = project();
    let root = project.path();
    write(
        root,
        "src/http/handlers/api/billing/routes.rs",
        "pub fn routes(route: &mut Router) {}\n",
    );
    write(root, "src/http/handlers/api/billing/openapi.rs", "pub struct Api;\n");
    succeeds(root, &["g", "aggregate", "invoice", "-c", "billing"]);

    let output = succeeds(root, &["g", "resource", "invoice", "-c", "billing"]);

    assert!(stdout(&output).contains("`billing` has its own routes.rs and openapi.rs"));
    let registry = read(root, HTTP_REGISTRY);
    assert!(registry.contains("api::billing::routes::routes(route);"));
    assert!(
        !registry.contains("invoices"),
        "the context's own unit wires its resources"
    );
    assert_eq!(
        count(root, "src/http/handlers/api/billing/mod.rs", "pub mod invoices;"),
        1,
        "it still compiles"
    );
}

#[test]
fn a_resource_needs_a_generated_aggregate_and_is_made_once() {
    let project = project();
    let root = project.path();

    let missing = cleanstack(root, &["g", "resource", "invoice", "-c", "billing"]);
    assert!(!missing.status.success());
    assert!(stderr(&missing).contains("cleanstack g aggregate invoice -c billing"));

    succeeds(root, &["g", "aggregate", "invoice", "-c", "billing"]);
    succeeds(root, &["g", "resource", "invoice", "-c", "billing"]);
    let again = cleanstack(root, &["g", "resource", "invoice", "-c", "billing"]);
    assert!(!again.status.success());
    assert!(stderr(&again).contains("already exists"));
}

#[test]
fn sync_registers_a_unit_written_by_hand_at_any_depth_and_forgets_a_removed_one() {
    let project = project();
    let root = project.path();
    write(
        root,
        "src/http/handlers/api/admin/reports/routes.rs",
        "pub fn routes(route: &mut Router) {}\n",
    );
    write(
        root,
        "src/http/handlers/api/admin/reports/openapi.rs",
        "pub struct Api;\n",
    );

    succeeds(root, &["sync"]);

    assert_eq!(count(root, "src/http/handlers/api/mod.rs", "pub mod admin;"), 1);
    assert_eq!(count(root, "src/http/handlers/api/admin/mod.rs", "pub mod reports;"), 1);
    assert_eq!(
        count(root, "src/http/handlers/api/admin/reports/mod.rs", "pub mod routes;"),
        1
    );
    assert_eq!(
        count(root, "src/http/handlers/api/admin/reports/mod.rs", "pub mod openapi;"),
        1
    );
    assert!(read(root, HTTP_REGISTRY).contains("api::admin::reports::routes::routes(route);"));

    fs::remove_dir_all(root.join("src/http/handlers/api/admin/reports")).unwrap();
    succeeds(root, &["sync"]);

    assert!(!read(root, HTTP_REGISTRY).contains("reports"));
}

#[test]
fn sync_ignores_other_files_and_warns_about_a_half_unit() {
    let project = project();
    let root = project.path();
    write(
        root,
        "src/http/handlers/api/identity/helpers.rs",
        "pub fn shared() {}\n",
    );
    write(
        root,
        "src/http/handlers/api/billing/refunds/routes.rs",
        "pub fn routes(route: &mut Router) {}\n",
    );

    let output = succeeds(root, &["sync"]);

    assert!(stderr(&output).contains(
        "left `src/http/handlers/api/billing/refunds` out of the registry: it has a `routes.rs` but no `openapi.rs`"
    ));
    assert!(!stderr(&output).contains("helpers"), "other files are simply not units");
    let registry = read(root, HTTP_REGISTRY);
    assert!(!registry.contains("helpers") && !registry.contains("refunds"));
}

#[test]
fn sync_routes_consumers_and_changes_nothing_when_in_step() {
    let project = project();
    let root = project.path();
    write(
        root,
        "core/infrastructure/src/identity/consumers.rs",
        "pub(crate) async fn consume() {}\n",
    );

    succeeds(root, &["sync"]);
    assert!(read(root, OUTBOX_REGISTRY).contains("crate::identity::consume(message).await?;"));

    let again = succeeds(root, &["sync", "--dry-run"]);
    assert!(stdout(&again).contains("nothing to change"));
}

#[test]
fn scaffold_generates_the_whole_stack_in_one_go() {
    let project = project();
    let root = project.path();

    let output = succeeds(root, &["g", "scaffold", "invoice", "-c", "billing"]);

    assert!(stdout(&output).contains("from the domain to `/api/invoices`"));
    assert!(root.join("core/domain/src/billing/invoice.rs").is_file());
    assert!(root.join("core/application/src/billing/update_invoice.rs").is_file());
    assert!(root.join("core/infrastructure/src/billing/invoice.rs").is_file());
    assert!(
        root.join("src/http/handlers/api/billing/invoices/handlers.rs")
            .is_file()
    );
    assert!(root.join("tests/invoices.rs").is_file());
    assert!(read(root, HTTP_REGISTRY).contains("api::billing::invoices::routes::routes(route);"));
    assert!(read(root, OUTBOX_REGISTRY).contains("Some((\"billing\", _))"));
}

#[test]
fn fields_reach_every_layer_and_the_resource_reads_them_back() {
    let project = project();
    let root = project.path();

    succeeds(
        root,
        &[
            "g",
            "aggregate",
            "invoice",
            "-c",
            "billing",
            "number",
            "total:int",
            "due_on:date?",
        ],
    );
    succeeds(root, &["g", "resource", "invoice", "-c", "billing"]);

    let domain = read(root, "core/domain/src/billing/invoice.rs");
    assert!(domain.contains("pub struct InvoiceNumber(String);"));
    assert!(domain.contains("pub due_on: Option<jiff::civil::Date>,"));
    assert!(domain.contains("\"billing.invalid_invoice_number\""));
    assert!(read(root, "core/domain/src/billing/mod.rs").contains("InvoiceId, InvoiceNumber}"));
    assert!(read(root, "core/application/src/billing/create_invoice.rs").contains("pub total: i64,"));
    let migration = fs::read_dir(root.join("database/migrations"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert!(
        fs::read_to_string(migration)
            .unwrap()
            .contains("table.date(\"due_on\").nullable();")
    );
    let handlers = read(root, "src/http/handlers/api/billing/invoices/handlers.rs");
    assert!(handlers.contains("pub number: String,") && handlers.contains("#[validate(date)]"));
    assert!(read(root, "tests/invoices.rs").contains(".assert_invalid(&[\"number\", \"total\"])"));
    assert_eq!(
        read(root, "core/domain/Cargo.toml"),
        "[package]\nname = \"domain\"\n\n[dependencies]\njiff.workspace = true\nuuid.workspace = true\n",
        "a date field needs jiff in the domain"
    );

    succeeds(
        root,
        &["g", "aggregate", "credit_note", "-c", "billing", "issued_on:date"],
    );
    assert_eq!(count(root, "core/domain/Cargo.toml", "jiff.workspace = true"), 1);
}

#[test]
fn inertia_adds_the_pages_a_web_unit_and_their_test() {
    let project = project();
    let root = project.path();

    succeeds(
        root,
        &[
            "g",
            "scaffold",
            "invoice",
            "-c",
            "billing",
            "number",
            "paid:bool",
            "--inertia",
        ],
    );

    let unit = "src/http/handlers/web/billing/invoices";
    let handlers = read(root, &format!("{unit}/handlers.rs"));
    assert!(
        handlers.contains("use crate::http::handlers::api::billing::invoices::handlers::{ChangedInvoice, NewInvoice};")
    );
    assert!(handlers.contains("\"Billing/Invoices/Index\""));
    assert!(
        read(root, &format!("{unit}/routes.rs")).contains("route.get(\"/invoices/{invoice}/edit\", handlers::edit);")
    );
    let edit = read(root, "resources/js/pages/Billing/Invoices/Edit.tsx");
    assert!(edit.contains("defaultChecked={invoice.paid}") && edit.contains("function Checkbox("));
    assert!(root.join("resources/js/pages/Billing/Invoices/Index.tsx").is_file());
    assert!(root.join("resources/js/pages/Billing/Invoices/Create.tsx").is_file());
    assert!(read(root, "tests/invoices_pages.rs").contains("(\"paid\", \"on\")"));
    assert_eq!(count(root, "src/http/handlers/mod.rs", "pub mod web;"), 1);
    assert!(read(root, HTTP_REGISTRY).contains("web::billing::invoices::routes::routes(route);"));
}

#[test]
fn the_glossary_and_the_context_map_follow_the_generators_in_both_languages() {
    let project = project();
    let root = project.path();
    for (file, contents) in [
        (
            "docs/glossary.md",
            "# Glossary\n\n## Identity context\n\n| Term | Meaning | In code |\n| --- | --- | --- |\n| User | Someone. | `domain::identity::User` |\n",
        ),
        (
            "docs/glossary.pt-BR.md",
            "# Glossário\n\n## Contexto identity\n\n| Termo (código) | Significado | No código |\n| --- | --- | --- |\n",
        ),
        (
            "docs/context-map.md",
            "# Context map\n\n## Published events\n\n| Event | Version | Payload | Reactions |\n| --- | --- | --- | --- |\n| `identity.user_removed` | 1 | `user_id`, `by` | broadcast (identity) |\n\nA closing note.\n",
        ),
        (
            "docs/context-map.pt-BR.md",
            "# Context map\n\n## Eventos publicados\n\n| Evento | Versão | Payload | Reações |\n| --- | --- | --- | --- |\n",
        ),
    ] {
        write(root, file, contents);
    }

    succeeds(root, &["g", "context", "shipping"]);
    succeeds(root, &["g", "scaffold", "invoice", "-c", "billing"]);
    succeeds(root, &["g", "use-case", "approve_invoice", "-c", "billing"]);
    succeeds(root, &["g", "event", "invoice_paid", "-c", "billing"]);
    succeeds(root, &["g", "consumer", "shipping", "--on", "billing.invoice_paid"]);
    succeeds(root, &["g", "consumer", "billing", "--on", "identity.user_removed"]);

    let glossary = read(root, "docs/glossary.md");
    assert!(glossary.ends_with(
        "## Billing context\n\n| Term | Meaning | In code |\n| --- | --- | --- |\n\
         | Invoice | _Describe it in the business's words._ | `domain::billing::Invoice` |\n\
         | Approve invoice | _Describe it in the business's words._ | `application::billing::ApproveInvoice` |\n"
    ));
    assert!(read(root, "docs/glossary.pt-BR.md").contains(
        "## Contexto billing\n\n| Termo (código) | Significado | No código |\n| --- | --- | --- |\n\
         | Invoice | _Descreva nas palavras do negócio._ | `domain::billing::Invoice` |"
    ));
    assert_eq!(glossary.matches("## Billing context").count(), 1);

    let map = read(root, "docs/context-map.md");
    assert!(map.contains(
        "| `identity.user_removed` | 1 | `user_id`, `by` | broadcast (identity), `OnIdentityUserRemoved` (billing) |\n\
         | `billing.invoice_created` | 1 | `id` | — |\n\
         | `billing.invoice_updated` | 1 | `id` | — |\n\
         | `billing.invoice_removed` | 1 | `id` | — |\n\
         | `billing.invoice_paid` | 1 | `id` | `OnBillingInvoicePaid` (shipping) |\n\nA closing note.\n"
    ));
    assert!(
        read(root, "docs/context-map.pt-BR.md")
            .contains("| `billing.invoice_paid` | 1 | `id` | `OnBillingInvoicePaid` (shipping) |")
    );
}

#[test]
fn an_older_layout_is_upgraded_before_generating_and_a_newer_one_is_refused() {
    let project = project();
    let root = project.path();
    write(
        root,
        "cleanstack.toml",
        "# Written by `cleanstack new`.\ntemplate = \"0.1.0\"\n",
    );

    let refused = cleanstack(root, &["g", "context", "billing"]);
    assert!(!refused.status.success());
    assert!(
        stderr(&refused)
            .contains("this project has layout 1 and this cleanstack generates layout 2; run `cleanstack upgrade`")
    );
    assert!(!root.join("core/domain/src/billing").exists());

    let upgrade = succeeds(root, &["upgrade"]);
    assert!(stdout(&upgrade).contains("Layout 2:") && stdout(&upgrade).contains("registry::web_routes(route);"));
    assert!(read(root, HTTP_REGISTRY).contains("pub fn web_routes("));
    succeeds(root, &["upgrade", "--done"]);
    assert_eq!(
        read(root, "cleanstack.toml"),
        "# Written by `cleanstack new`.\ntemplate = \"0.1.0\"\nlayout = 2\n"
    );
    assert!(stdout(&succeeds(root, &["upgrade"])).contains("already has layout 2"));
    succeeds(root, &["g", "context", "billing"]);

    write(root, "cleanstack.toml", "framework = \"actix\"\nlayout = 2\n");
    let other = cleanstack(root, &["g", "context", "shipping"]);
    assert!(
        stderr(&other)
            .contains("built on `actix`, and this cleanstack generates only for [\"laravel-rust\", \"axum\"]")
    );

    write(root, "cleanstack.toml", "layout = 9\n");
    let newer = cleanstack(root, &["g", "context", "shipping"]);
    assert!(stderr(&newer).contains("newer than this cleanstack's (2); update cleanstack"));
}

#[test]
fn unknown_field_types_are_refused() {
    let project = project();

    let output = cleanstack(
        project.path(),
        &["g", "scaffold", "invoice", "-c", "billing", "total:money"],
    );

    assert!(!output.status.success());
    assert!(stderr(&output).contains("unknown type `money`"));
    assert!(!project.path().join("core/domain/src/billing").exists());
}

#[test]
fn an_event_is_appended_with_its_version_and_gets_a_delivery() {
    let project = project();
    let root = project.path();
    succeeds(root, &["g", "context", "billing"]);

    succeeds(root, &["g", "event", "invoice_paid", "-c", "billing"]);
    succeeds(root, &["g", "event", "invoice_paid", "-c", "billing", "--version", "2"]);

    let integration = read(root, "core/infrastructure/src/billing/integration.rs");
    assert!(integration.contains("pub struct InvoicePaidV1 "));
    assert!(integration.contains("pub struct InvoicePaidV2 "));
    assert!(integration.contains("const TYPE: &'static str = \"billing.invoice_paid\";"));
    assert!(integration.contains("const VERSION: i32 = 2;"));
    assert!(root.join("core/infrastructure/src/billing/delivery.rs").is_file());
    assert!(read(root, OUTBOX_REGISTRY).contains("Some((\"billing\", _))"));

    let again = cleanstack(root, &["g", "event", "invoice_paid", "-c", "billing"]);
    assert!(!again.status.success() && stderr(&again).contains("already exists"));
    let skipped = cleanstack(root, &["g", "event", "invoice_paid", "-c", "billing", "--version", "4"]);
    assert!(!skipped.status.success() && stderr(&skipped).contains("versions follow each other"));
}

#[test]
fn a_consumer_reads_another_context_s_event_through_its_own_type() {
    let project = project();
    let root = project.path();
    succeeds(root, &["g", "context", "shipping"]);

    succeeds(root, &["g", "consumer", "shipping", "--on", "billing.invoice_paid"]);
    succeeds(root, &["g", "consumer", "shipping", "--on", "identity.user_removed"]);

    let consumer = read(
        root,
        "core/infrastructure/src/shipping/consumers/billing_invoice_paid.rs",
    );
    assert!(consumer.contains("(\"billing.invoice_paid\", 1)"));
    assert!(consumer.contains("pub struct OnBillingInvoicePaid"));
    assert!(consumer.contains("inbox::once(\"shipping.on_billing_invoice_paid\""));
    assert!(
        !consumer.contains("domain::billing") && !consumer.contains("crate::billing"),
        "it never imports billing"
    );
    assert!(root.join("tests/shipping_on_billing_invoice_paid.rs").is_file());

    let module = read(root, "core/infrastructure/src/shipping/consumers/mod.rs");
    assert!(module.contains("billing_invoice_paid::consume(message).await?;"));
    assert!(module.contains("identity_user_removed::consume(message).await?;"));
    assert_eq!(
        count(root, "core/infrastructure/src/shipping/mod.rs", "pub mod consumers;"),
        1
    );
    assert!(read(root, OUTBOX_REGISTRY).contains("crate::shipping::consume(message).await?;"));
}

#[test]
fn a_consumer_needs_a_named_event_and_respects_a_hand_written_consumers_file() {
    let project = project();
    let root = project.path();
    succeeds(root, &["g", "context", "shipping"]);

    let unnamed = cleanstack(root, &["g", "consumer", "shipping", "--on", "invoice_paid"]);
    assert!(!unnamed.status.success() && stderr(&unnamed).contains("<context>.<event>"));

    write(
        root,
        "core/infrastructure/src/shipping/consumers.rs",
        "pub(crate) async fn consume() {}\n",
    );
    let single_file = cleanstack(root, &["g", "consumer", "shipping", "--on", "billing.invoice_paid"]);
    assert!(!single_file.status.success());
    assert!(stderr(&single_file).contains("add the reaction to `billing.invoice_paid` there"));
}

#[test]
fn a_use_case_is_a_command_by_default_and_a_query_on_request() {
    let project = project();
    let root = project.path();
    succeeds(root, &["g", "context", "billing"]);

    succeeds(root, &["g", "use-case", "approve_invoice", "-c", "billing"]);
    succeeds(root, &["g", "use-case", "find_invoices", "-c", "billing", "--query"]);

    assert!(read(root, "core/application/src/billing/approve_invoice.rs").contains("pub struct ApproveInvoice<U>"));
    assert!(read(root, "core/application/src/billing/find_invoices.rs").contains("pub struct FindInvoices;"));
    let module = read(root, "core/application/src/billing/mod.rs");
    assert!(module.contains("pub use approve_invoice::{ApproveInvoice, ApproveInvoiceCommand, ApproveInvoiceOutput};"));
    assert!(module.contains("pub use find_invoices::{FindInvoices, FindInvoicesOutput, FindInvoicesQuery};"));
    let composition = read(root, "src/use_cases/billing.rs");
    assert!(composition.contains("pub fn approve_invoice()") && composition.contains("pub fn find_invoices()"));
}

#[test]
fn a_use_case_needs_an_existing_context() {
    let project = project();

    let output = cleanstack(project.path(), &["g", "use-case", "approve_invoice", "-c", "billing"]);

    assert!(!output.status.success());
    assert!(stderr(&output).contains("cleanstack g context billing"));
}

/// Generates into a copy of this repository and compiles the result. Slow, so CI runs it apart:
/// `cargo test -p cleanstack -- --ignored`.
#[test]
#[ignore = "copies the repository and compiles it"]
fn generated_code_compiles_and_passes_its_tests() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../references/laravel-rust");
    let copy = tempfile::tempdir().unwrap();
    copy_project(&workspace, copy.path());
    let target = std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| workspace.join("target"), PathBuf::from);

    for args in [
        &["g", "context", "shipping"][..],
        &[
            "g",
            "aggregate",
            "invoice",
            "-c",
            "billing",
            "number",
            "total:int",
            "paid:bool",
            "due_on:date?",
            "notes:text?",
            "customer_id:uuid",
        ],
        &["g", "aggregate", "credit_note", "-c", "billing"],
        &[
            "g",
            "aggregate",
            "parcel",
            "-c",
            "shipping",
            "--events",
            "none",
            "weight:int",
            "fragile:bool?",
        ],
        &["g", "resource", "credit_note", "-c", "billing"],
        &["g", "resource", "invoice", "-c", "billing"],
        &["g", "resource", "parcel", "-c", "shipping", "--flat", "--inertia"],
        &["g", "use-case", "approve_invoice", "-c", "billing"],
        &["g", "use-case", "find_invoices", "-c", "billing", "--query"],
        &[
            "g",
            "scaffold",
            "carrier",
            "-c",
            "shipping",
            "name",
            "code:string?",
            "active:bool",
            "--inertia",
        ],
        &["g", "event", "invoice_paid", "-c", "billing"],
        &["g", "event", "invoice_paid", "-c", "billing", "--version", "2"],
        &["g", "consumer", "shipping", "--on", "billing.invoice_paid"],
        &["g", "consumer", "shipping", "--on", "identity.user_removed"],
    ] {
        succeeds(copy.path(), args);
    }

    for args in [
        &["check", "--workspace", "--all-targets"][..],
        &["test", "-p", "domain", "-p", "application"],
        &["test", "--test", "architecture"],
        &["test", "--test", "openapi", "every_operation_has_a_unique_id"],
    ] {
        let status = Command::new(env!("CARGO"))
            .args(args)
            .current_dir(copy.path())
            .env("CARGO_TARGET_DIR", &target)
            .status()
            .unwrap();
        assert!(status.success(), "cargo {args:?} failed on the generated code");
    }
}

/// Copies the repository without build output, dependencies, history or runtime files (it keeps
/// only the `.gitignore` files of `storage/`, which the project template lists).
fn copy_project(from: &Path, to: &Path) {
    copy_tree(from, to, false);
}

fn copy_tree(from: &Path, to: &Path, in_storage: bool) {
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        let name = name.to_str().unwrap_or_default();
        if ["target", "node_modules", ".git"].contains(&name) {
            continue;
        }

        let destination = to.join(name);
        if entry.file_type().unwrap().is_dir() {
            fs::create_dir_all(&destination).unwrap();
            copy_tree(&entry.path(), &destination, in_storage || name == "storage");
        } else if !in_storage || name == ".gitignore" {
            fs::copy(entry.path(), destination).unwrap();
        }
    }
}
