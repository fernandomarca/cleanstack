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

/// The few files the generators and `sync` read in an Axum project: the `identity`
/// foundation's shape, with the queue's job markers and a migration.
fn axum_project(stack: &str) -> TempDir {
    let root = tempfile::tempdir().unwrap();

    let toml = format!("framework = \"axum\"\nstack = \"{stack}\"\nlayout = 2\n");
    for (file, contents) in [
        ("cleanstack.toml", toml.as_str()),
        ("core/domain/src/lib.rs", "pub mod identity;\npub mod shared;\n"),
        ("core/application/src/lib.rs", "pub mod identity;\npub mod ports;\n"),
        (
            "core/domain/Cargo.toml",
            "[package]\nname = \"domain\"\n\n[dependencies]\nuuid.workspace = true\n",
        ),
        (
            "core/infrastructure/src/lib.rs",
            "pub mod identity;\npub mod inbox;\npub mod outbox;\npub mod queue;\npub mod shared;\n\nmod registry;\n",
        ),
        ("core/infrastructure/src/identity/mod.rs", "mod delivery;\n"),
        (
            "core/infrastructure/src/identity/delivery.rs",
            "pub(crate) async fn deliver(db: &Database, message: &OutboxMessage) {}\n",
        ),
        ("core/infrastructure/src/outbox/mod.rs", "pub fn relay() {}\n"),
        ("core/infrastructure/src/inbox/mod.rs", "pub fn once() {}\n"),
        (
            "core/infrastructure/src/queue/mod.rs",
            "pub enum Job {\n    // cleanstack:jobs:variants:start\n    // cleanstack:jobs:variants:end\n}\n\
             impl Job {\n    fn name(&self) {\n        match self {\n            // cleanstack:jobs:names:start\n            // cleanstack:jobs:names:end\n        }\n    }\n    \
             fn correlation_id(&self) {\n        match self {\n            // cleanstack:jobs:correlation:start\n            // cleanstack:jobs:correlation:end\n        }\n    }\n    \
             fn set_correlation_id(&mut self) {\n        match self {\n            // cleanstack:jobs:set-correlation:start\n            // cleanstack:jobs:set-correlation:end\n        }\n    }\n    \
             fn policy(&self) {\n        match self {\n            // cleanstack:jobs:policy:start\n            // cleanstack:jobs:policy:end\n        }\n    }\n    \
             fn handle(&self) {\n        match self {\n            // cleanstack:jobs:handle:start\n            // cleanstack:jobs:handle:end\n        }\n    }\n}\n",
        ),
        ("core/infrastructure/src/shared/mod.rs", "pub struct Database;\n"),
        (
            "src/use_cases/mod.rs",
            "pub mod identity;\n\npub type Transaction = SeaOrmUnitOfWork;\n",
        ),
        ("src/http/handlers/mod.rs", "pub mod api;\npub mod health;\n"),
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
            "pub fn routes() -> Router<AppState> {\n    Router::new()\n        .route(\"/users\", get(handlers::index).post(handlers::store))\n        .route(\"/users/{user}\", get(handlers::show).put(handlers::update).delete(handlers::destroy))\n}\n",
        ),
        ("src/http/handlers/api/identity/users/openapi.rs", "pub struct Api;\n"),
        (
            "migration/src/m00010101_000000_create_users_table.rs",
            "pub struct Migration;\n",
        ),
        ("migration/src/lib.rs", "// the migrator\n"),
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
            "# Context map\n\n## Published events\n\n| Event | Version | Payload | Reactions |\n| --- | --- | --- | --- |\n| `identity.user_removed` | 1 | `user_id`, `by` | audit listener (identity) |\n",
        ),
        (
            "docs/context-map.pt-BR.md",
            "# Context map\n\n## Eventos publicados\n\n| Evento | Versão | Payload | Reações |\n| --- | --- | --- | --- |\n",
        ),
    ] {
        write(root.path(), file, contents);
    }

    root
}

#[test]
fn an_axum_scaffold_generates_seaorm_adapters_a_migration_and_the_api_unit() {
    let project = axum_project("api");
    let root = project.path();

    let output = succeeds(
        root,
        &[
            "g",
            "scaffold",
            "invoice",
            "-c",
            "billing",
            "number",
            "notes:text?",
            "total:int",
            "paid:bool",
            "due_on:date?",
            "customer_id:uuid",
        ],
    );

    assert!(stdout(&output).contains("cargo run -- migrate"), "{}", stdout(&output));
    // The core is the shared one.
    assert!(read(root, "core/domain/src/billing/invoice.rs").contains("pub struct Invoice {"));
    assert!(read(root, "core/application/src/billing/create_invoice.rs").contains("pub struct CreateInvoiceCommand"));

    let adapters = read(root, "core/infrastructure/src/billing/invoice.rs");
    assert!(adapters.contains("#[sea_orm(table_name = \"invoices\")]"), "{adapters}");
    assert!(adapters.contains("pub struct SeaOrmInvoiceRepository {"));
    assert!(adapters.contains("pub struct SeaOrmInvoiceQueries {"));
    assert!(adapters.contains("pub struct OutboxInvoiceEvents {"));
    assert!(adapters.contains("crate::outbox::record(&self.db, &InvoiceCreatedV1 { id: id.value() })"));
    assert!(adapters.contains("pub due_on: Option<Date>,"));
    assert!(!adapters.contains("laravel"), "no Laravel code: {adapters}");
    let module = read(root, "core/infrastructure/src/billing/mod.rs");
    for export in [
        "InvoiceModel",
        "SeaOrmInvoiceQueries",
        "SeaOrmInvoiceRepository",
        "OutboxInvoiceEvents",
    ] {
        assert!(module.contains(export), "{export} is exported: {module}");
    }

    let migrations: Vec<String> = fs::read_dir(root.join("migration/src"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains("create_invoices_table"))
        .collect();
    assert_eq!(migrations.len(), 1, "{migrations:?}");
    assert!(migrations[0].starts_with('m'), "{}", migrations[0]);
    let migration = read(root, &format!("migration/src/{}", migrations[0]));
    assert!(migration.contains(".col(string_len(\"number\", 255))"), "{migration}");
    assert!(migration.contains(".col(date_null(\"due_on\"))"), "{migration}");
    assert!(migration.contains("impl MigrationTrait for Migration"));
    let migrator = read(root, "migration/src/lib.rs");
    assert!(
        migrator.contains(&format!("mod {};", migrations[0].trim_end_matches(".rs"))),
        "{migrator}"
    );
    assert!(
        migrator.contains("m00010101_000000_create_users_table::Migration"),
        "the foundation stays: {migrator}"
    );

    let composition = read(root, "src/use_cases/billing.rs");
    assert!(
        composition.contains("pub fn create_invoice(\n    db: &infrastructure::shared::Database,"),
        "{composition}"
    );
    assert!(composition.contains("infrastructure::billing::OutboxInvoiceEvents::new(db.clone())"));
    assert!(composition.contains("super::transaction(db)"));

    let unit = "src/http/handlers/api/billing/invoices";
    let handlers = read(root, &format!("{unit}/handlers.rs"));
    assert!(handlers.contains("operation_id = \"invoices.store\""));
    assert!(handlers.contains("Validated(input): Validated<NewInvoice>"));
    assert!(handlers.contains("#[validate(required, length(min = 1, max = 255))]"));
    assert!(handlers.contains("pub due_on: Option<jiff::civil::Date>,"));
    assert!(!handlers.contains("laravel"), "no Laravel code: {handlers}");
    let routes = read(root, &format!("{unit}/routes.rs"));
    assert!(
        routes.contains(".route(\"/invoices\", get(handlers::index).post(handlers::store))"),
        "{routes}"
    );
    assert!(read(root, &format!("{unit}/openapi.rs")).contains("pub struct Api;"));
    assert!(read(root, "tests/invoices.rs").contains("test_db_or_skip!()"));

    let registry = read(root, HTTP_REGISTRY);
    assert!(
        registry.contains(".merge(api::billing::invoices::routes::routes())"),
        "{registry}"
    );
    assert!(
        registry.contains(".merge(api::identity::users::routes::routes())"),
        "existing units stay: {registry}"
    );
    assert!(registry.contains("(\"post\", \"/api/invoices\")"), "{registry}");
    assert!(
        registry.contains("(\"delete\", \"/api/invoices/{invoice}\")"),
        "{registry}"
    );
    assert!(registry.contains("(\"get\", \"/api/users/{user}\")"), "{registry}");
    assert!(
        registry.contains(".merge_from(api::billing::invoices::openapi::Api::openapi())"),
        "{registry}"
    );

    let outbox = read(root, OUTBOX_REGISTRY);
    assert!(
        outbox.contains("Some((\"billing\", _)) => crate::billing::deliver(message).await,"),
        "{outbox}"
    );
    assert!(
        outbox.contains("Some((\"identity\", _)) => crate::identity::deliver(db, message).await,"),
        "a hand-written delivery keeps its signature: {outbox}"
    );

    // The glossary and the context map follow, in both languages.
    assert!(
        read(root, "docs/glossary.md")
            .contains("| Invoice | _Describe it in the business's words._ | `domain::billing::Invoice` |")
    );
    assert!(read(root, "docs/glossary.pt-BR.md").contains("## Contexto billing"));
    assert!(read(root, "docs/context-map.md").contains("| `billing.invoice_created` | 1 | `id` | — |"));
    assert!(read(root, "docs/context-map.pt-BR.md").contains("| `billing.invoice_created` | 1 | `id` | — |"));
}

#[test]
fn an_axum_aggregate_may_keep_its_events_out_of_the_outbox_and_joins_an_existing_context() {
    let project = axum_project("api");
    let root = project.path();
    succeeds(root, &["g", "aggregate", "invoice", "-c", "billing"]);

    succeeds(
        root,
        &[
            "g",
            "aggregate",
            "parcel",
            "-c",
            "billing",
            "--events",
            "none",
            "weight:int",
        ],
    );

    let adapters = read(root, "core/infrastructure/src/billing/parcel.rs");
    assert!(!adapters.contains("OutboxParcelEvents"), "{adapters}");
    assert!(read(root, "src/use_cases/billing.rs").contains("infrastructure::shared::DiscardEvents"));
    assert_eq!(count(root, "core/domain/src/lib.rs", "pub mod billing;"), 1);
    assert_eq!(
        read(root, OUTBOX_REGISTRY).matches("\"billing\"").count(),
        1,
        "routed once"
    );
}

#[test]
fn axum_inertia_adds_the_pages_a_web_unit_and_their_test() {
    let project = axum_project("full");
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

    // The API unit is still generated, and the pages get a web unit beside it.
    assert!(
        root.join("src/http/handlers/api/billing/invoices/handlers.rs")
            .is_file()
    );
    let unit = "src/http/handlers/web/billing/invoices";
    for file in ["mod.rs", "handlers.rs", "routes.rs"] {
        assert!(root.join(format!("{unit}/{file}")).is_file(), "{unit}/{file}");
    }
    let handlers = read(root, &format!("{unit}/handlers.rs"));
    assert!(handlers.contains("\"Billing/Invoices/Index\""), "{handlers}");
    assert!(handlers.contains("\"Billing/Invoices/Create\""), "{handlers}");
    assert!(handlers.contains("\"Billing/Invoices/Edit\""), "{handlers}");
    let routes = read(root, &format!("{unit}/routes.rs"));
    assert!(routes.contains("\"/invoices\""), "{routes}");
    assert!(routes.contains("\"/invoices/create\""), "{routes}");
    assert!(routes.contains("\"/invoices/{invoice}/edit\""), "{routes}");
    assert!(routes.contains("handlers::edit"), "{routes}");

    for page in ["Index", "Create", "Edit"] {
        assert!(
            root.join(format!("resources/js/pages/Billing/Invoices/{page}.tsx"))
                .is_file(),
            "{page}.tsx"
        );
    }
    let edit = read(root, "resources/js/pages/Billing/Invoices/Edit.tsx");
    assert!(
        edit.contains("defaultChecked={invoice.paid}") && edit.contains("function Checkbox("),
        "{edit}"
    );
    let pages_test = read(root, "tests/invoices_pages.rs");
    assert!(pages_test.contains("Billing/Invoices/Index"), "{pages_test}");
    assert!(pages_test.contains("(\"paid\", \"on\")"), "{pages_test}");

    assert_eq!(count(root, "src/http/handlers/mod.rs", "pub mod web;"), 1);
    let registry = read(root, HTTP_REGISTRY);
    assert!(registry.contains("pub fn web_routes("), "{registry}");
    assert!(
        registry.contains("web::billing::invoices::routes::routes()"),
        "{registry}"
    );
}

#[test]
fn axum_inertia_works_for_a_resource_with_a_context_and_flat() {
    let project = axum_project("full");
    let root = project.path();

    succeeds(root, &["g", "aggregate", "credit_note", "-c", "billing"]);
    succeeds(root, &["g", "resource", "credit_note", "-c", "billing", "--inertia"]);
    assert!(
        root.join("src/http/handlers/web/billing/credit_notes/routes.rs")
            .is_file()
    );
    assert!(root.join("resources/js/pages/Billing/CreditNotes/Index.tsx").is_file());
    assert!(root.join("tests/credit_notes_pages.rs").is_file());
    assert!(read(root, HTTP_REGISTRY).contains("web::billing::credit_notes::routes::routes()"));

    succeeds(root, &["g", "aggregate", "parcel", "-c", "shipping"]);
    succeeds(
        root,
        &["g", "resource", "parcel", "-c", "shipping", "--flat", "--inertia"],
    );
    assert!(
        root.join("src/http/handlers/web/parcels/routes.rs").is_file(),
        "a flat resource lives directly under web"
    );
    assert!(
        root.join("resources/js/pages/Parcels/Index.tsx").is_file(),
        "and its pages directly under pages"
    );
    assert!(root.join("tests/parcels_pages.rs").is_file());
    assert!(read(root, HTTP_REGISTRY).contains("web::parcels::routes::routes()"));
}

#[test]
fn axum_inertia_is_refused_in_an_api_project_and_nothing_is_written() {
    let project = axum_project("api");
    let root = project.path();

    let refused = cleanstack(root, &["g", "scaffold", "invoice", "-c", "billing", "--inertia"]);
    assert!(!refused.status.success());
    assert!(stderr(&refused).contains("serves only an API"), "{}", stderr(&refused));
    assert!(!root.join("core/domain/src/billing").exists(), "nothing was written");

    succeeds(root, &["g", "aggregate", "invoice", "-c", "billing"]);
    let refused = cleanstack(root, &["g", "resource", "invoice", "-c", "billing", "--inertia"]);
    assert!(!refused.status.success());
    assert!(stderr(&refused).contains("serves only an API"), "{}", stderr(&refused));
    assert!(!root.join("src/http/handlers/web").exists(), "nothing was written");

    // Without pages, the same scaffold still works in an API project.
    succeeds(root, &["g", "scaffold", "parcel", "-c", "shipping"]);
    assert!(
        root.join("src/http/handlers/api/shipping/parcels/handlers.rs")
            .is_file()
    );
}

#[test]
fn axum_sync_registers_a_web_unit_written_by_hand_and_forgets_a_removed_one() {
    let project = axum_project("full");
    let root = project.path();
    write(
        root,
        "src/http/handlers/web/billing/invoices/handlers.rs",
        "pub async fn index() {}\n",
    );
    write(
        root,
        "src/http/handlers/web/billing/invoices/routes.rs",
        "pub fn routes() -> Router<AppState> {\n    Router::new().route(\"/invoices\", get(handlers::index))\n}\n",
    );

    succeeds(root, &["sync"]);

    assert_eq!(count(root, "src/http/handlers/mod.rs", "pub mod web;"), 1);
    assert_eq!(count(root, "src/http/handlers/web/mod.rs", "pub mod billing;"), 1);
    assert_eq!(
        count(root, "src/http/handlers/web/billing/mod.rs", "pub mod invoices;"),
        1
    );
    assert_eq!(
        count(root, "src/http/handlers/web/billing/invoices/mod.rs", "pub mod routes;"),
        1
    );
    let registry = read(root, HTTP_REGISTRY);
    assert!(registry.contains("pub fn web_routes("), "{registry}");
    assert!(
        registry.contains("web::billing::invoices::routes::routes()"),
        "{registry}"
    );
    assert!(
        registry.contains("api::identity::users::routes::routes()"),
        "the API units stay: {registry}"
    );

    let again = succeeds(root, &["sync", "--dry-run"]);
    assert!(stdout(&again).contains("nothing to change"), "{}", stdout(&again));

    fs::remove_dir_all(root.join("src/http/handlers/web/billing/invoices")).unwrap();
    succeeds(root, &["sync"]);
    assert!(
        !read(root, HTTP_REGISTRY).contains("invoices"),
        "a removed web unit is forgotten"
    );
}

#[test]
fn axum_sync_leaves_web_units_out_of_an_api_project() {
    let project = axum_project("api");
    let root = project.path();
    write(
        root,
        "src/http/handlers/web/billing/invoices/routes.rs",
        "pub fn routes() -> Router<AppState> {\n    Router::new()\n}\n",
    );

    succeeds(root, &["sync"]);

    let registry = read(root, HTTP_REGISTRY);
    assert!(!registry.contains("web_routes"), "{registry}");
    assert!(!registry.contains("invoices"), "{registry}");
}

#[test]
fn an_axum_consumer_is_wired_into_the_queue_and_the_registries() {
    let project = axum_project("api");
    let root = project.path();
    succeeds(root, &["g", "context", "shipping"]);
    succeeds(root, &["g", "event", "invoice_paid", "-c", "shipping"]);

    succeeds(root, &["g", "consumer", "shipping", "--on", "billing.invoice_paid"]);
    succeeds(root, &["g", "consumer", "shipping", "--on", "identity.user_removed"]);

    let consumer = read(
        root,
        "core/infrastructure/src/shipping/consumers/billing_invoice_paid.rs",
    );
    assert!(consumer.contains("(\"billing.invoice_paid\", 1)"), "{consumer}");
    assert!(
        consumer.contains("Job::ShippingOnBillingInvoicePaid(OnBillingInvoicePaid {"),
        "{consumer}"
    );
    assert!(consumer.contains("inbox::once(") && consumer.contains("\"shipping.on_billing_invoice_paid\""));
    assert!(!consumer.contains("domain::billing") && !consumer.contains("crate::billing"));
    assert!(root.join("tests/shipping_on_billing_invoice_paid.rs").is_file());

    let module = read(root, "core/infrastructure/src/shipping/consumers/mod.rs");
    assert!(
        module.contains("billing_invoice_paid::consume(message).await?;"),
        "{module}"
    );
    assert!(
        module.contains("identity_user_removed::consume(message).await?;"),
        "{module}"
    );
    assert!(read(root, OUTBOX_REGISTRY).contains("crate::shipping::consume(message).await?;"));

    let queue = read(root, "core/infrastructure/src/queue/mod.rs");
    assert!(
        queue.contains("#[serde(rename = \"shipping.on_billing_invoice_paid\")]"),
        "{queue}"
    );
    assert!(
        queue.contains("crate::shipping::consumers::billing_invoice_paid::OnBillingInvoicePaid"),
        "{queue}"
    );
    assert!(
        queue.contains("Self::ShippingOnIdentityUserRemoved(job) => job.handle(&context.db).await,"),
        "{queue}"
    );
    assert!(
        queue.contains("Self::ShippingOnBillingInvoicePaid(_) => (") && queue.contains("const {"),
        "{queue}"
    );

    // Sync is idempotent, and removing a consumer removes its job.
    let again = succeeds(root, &["sync", "--dry-run"]);
    assert!(stdout(&again).contains("nothing to change"), "{}", stdout(&again));
    fs::remove_file(root.join("core/infrastructure/src/shipping/consumers/billing_invoice_paid.rs")).unwrap();
    succeeds(root, &["sync"]);
    assert!(!read(root, "core/infrastructure/src/queue/mod.rs").contains("OnBillingInvoicePaid"));
}

#[test]
fn an_axum_queue_without_job_markers_is_refused_with_what_to_add() {
    let project = axum_project("api");
    let root = project.path();
    write(root, "core/infrastructure/src/queue/mod.rs", "pub enum Job {}\n");
    succeeds(root, &["sync"]);

    succeeds(root, &["g", "context", "shipping"]);
    let refused = cleanstack(root, &["g", "consumer", "shipping", "--on", "billing.invoice_paid"]);

    assert!(!refused.status.success());
    assert!(
        stderr(&refused).contains("cleanstack:jobs:variants:start"),
        "{}",
        stderr(&refused)
    );
    assert!(
        !root.join("core/infrastructure/src/shipping/consumers").exists(),
        "nothing was written"
    );
}

#[test]
fn an_axum_use_case_and_event_follow_the_framework() {
    let project = axum_project("api");
    let root = project.path();
    succeeds(root, &["g", "context", "billing"]);

    let output = succeeds(root, &["g", "use-case", "approve_invoice", "-c", "billing"]);
    assert!(
        stdout(&output).contains("use_cases::billing::approve_invoice(&db)"),
        "{}",
        stdout(&output)
    );
    succeeds(root, &["g", "use-case", "find_invoices", "-c", "billing", "--query"]);
    let composition = read(root, "src/use_cases/billing.rs");
    assert!(
        composition.contains("pub fn approve_invoice(\n    db: &infrastructure::shared::Database,"),
        "{composition}"
    );
    assert!(composition.contains("pub fn find_invoices()"), "{composition}");

    let output = succeeds(root, &["g", "event", "invoice_paid", "-c", "billing"]);
    assert!(
        stdout(&output).contains("crate::outbox::record(&self.db, &InvoicePaidV1 { id })"),
        "{}",
        stdout(&output)
    );
    assert!(read(root, "core/infrastructure/src/billing/delivery.rs").contains("deliver(message: &OutboxMessage)"));
    assert!(read(root, OUTBOX_REGISTRY).contains("Some((\"billing\", _))"));
}

#[test]
fn axum_sync_rewrites_the_registries_and_changes_nothing_when_in_step() {
    let project = axum_project("api");
    let root = project.path();

    succeeds(root, &["sync"]);

    let registry = read(root, HTTP_REGISTRY);
    assert!(registry.contains("(\"put\", \"/api/users/{user}\")"), "{registry}");
    assert!(read(root, "migration/src/lib.rs").contains("mod m00010101_000000_create_users_table;"));
    let again = succeeds(root, &["sync", "--dry-run"]);
    assert!(stdout(&again).contains("nothing to change"), "{}", stdout(&again));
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

/// The Axum twin of the test above (ADR 0008): generates into a copy of the Axum
/// reference, a full-stack project as the reference itself is — a scaffold with every field kind in a new context, an aggregate joining it,
/// one in an existing context without the outbox, a resource, use cases, an event and
/// consumers — and compiles and tests the result. The database suites run for real when
/// `TEST_DATABASE_URL`/`TEST_REDIS_URL` are set, as in the reference itself.
#[test]
#[ignore = "copies the repository and compiles it"]
fn generated_axum_code_compiles_and_passes_its_tests() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../references/axum");
    let copy = tempfile::tempdir().unwrap();
    copy_project(&workspace, copy.path());
    write(
        copy.path(),
        "cleanstack.toml",
        "framework = \"axum\"\nstack = \"full\"\nlayout = 2\n",
    );
    let target = std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| workspace.join("target"), PathBuf::from);

    for args in [
        &["g", "context", "shipping"][..],
        &[
            "g",
            "scaffold",
            "invoice",
            "-c",
            "billing",
            "number",
            "notes:text?",
            "total:int",
            "paid:bool",
            "due_on:date?",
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
        &["g", "resource", "parcel", "-c", "shipping", "--flat"],
        &["g", "use-case", "approve_invoice", "-c", "billing"],
        &["g", "use-case", "find_invoices", "-c", "billing", "--query"],
        &["g", "event", "invoice_paid", "-c", "billing"],
        &["g", "event", "invoice_paid", "-c", "billing", "--version", "2"],
        &["g", "consumer", "shipping", "--on", "billing.invoice_paid"],
        &["g", "consumer", "shipping", "--on", "identity.user_removed"],
        &["sync"],
    ] {
        succeeds(copy.path(), args);
    }

    for args in [
        &["clippy", "--workspace", "--all-targets", "--", "-D", "warnings"][..],
        &["test", "--workspace"],
    ] {
        let status = Command::new(env!("CARGO"))
            .args(args)
            .current_dir(copy.path())
            .env("CARGO_TARGET_DIR", &target)
            .status()
            .unwrap();
        assert!(status.success(), "cargo {args:?} failed on the generated Axum code");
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
