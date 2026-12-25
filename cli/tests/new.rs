use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

fn cleanstack(directory: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_cleanstack"))
        .args(args)
        .current_dir(directory)
        .output()
        .unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn files(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name == "target") {
                continue;
            }
            found.extend(files(&path));
        } else {
            found.push(path);
        }
    }
    found
}

fn new_project(name: &str) -> (TempDir, PathBuf) {
    new_project_with(name, &[])
}

fn new_project_with(name: &str, flags: &[&str]) -> (TempDir, PathBuf) {
    let parent = tempfile::tempdir().unwrap();
    let args: Vec<&str> = ["new", name].into_iter().chain(flags.iter().copied()).collect();
    let output = cleanstack(parent.path(), &args);
    assert!(output.status.success(), "{}", stderr(&output));
    let root = parent.path().join(name);

    (parent, root)
}

#[test]
fn a_new_project_holds_the_foundation_and_identity_but_not_the_example() {
    let (_parent, root) = new_project("demo-shop");
    let read = |file: &str| fs::read_to_string(root.join(file)).unwrap();

    for kept in [
        "core/domain/src/identity/user.rs",
        "core/infrastructure/src/outbox/mod.rs",
        "core/infrastructure/src/inbox/mod.rs",
        "src/http/handlers/api/identity/users/routes.rs",
        "tests/architecture.rs",
        "docs/adr/0003-integration-between-contexts.md",
        "Dockerfile",
        ".github/workflows/ci.yml",
        "resources/js/app.tsx",
        "src/routes/web.rs",
        "package.json",
    ] {
        assert!(root.join(kept).is_file(), "{kept} is part of the foundation");
    }
    for left_out in [
        "core/domain/src/sales",
        "src/http/handlers/api/sales",
        "src/use_cases/sales.rs",
        "tests/orders.rs",
        "tests/departed_customers.rs",
        "cli",
        "docs/system-design.excalidraw",
        "LICENSE.md",
    ] {
        assert!(!root.join(left_out).exists(), "{left_out} stays out of new projects");
    }

    for file in files(&root) {
        let Ok(text) = fs::read_to_string(&file) else { continue };
        assert!(
            !text.contains("cleanstack:skip"),
            "{} keeps a skip marker",
            file.display()
        );
        assert!(
            !text
                .lines()
                .any(|line| line.contains("cleanstack:web:") && !line.contains("`cleanstack:web:")),
            "{} keeps a web marker",
            file.display()
        );
    }

    assert!(read("Cargo.toml").contains("name = \"demo-shop\""));
    assert!(
        !read("Cargo.toml").contains("\"cli\""),
        "the CLI is not a member of new projects"
    );
    assert!(!read("Cargo.lock").contains("name = \"cleanstack\""));
    assert!(read(".env.example").starts_with("APP_NAME=\"Demo Shop\""));
    assert!(read("Dockerfile").contains("target/release/demo-shop"));
    assert!(read("README.md").starts_with("# demo-shop"));
    assert!(
        read("core/infrastructure/src/registry.rs").contains("Some((\"identity\", _))"),
        "the outbox registry is written for the new project"
    );
    assert!(read("src/http/registry.rs").contains("api::identity::users::routes::routes(route);"));
    for file in files(&root) {
        let Ok(text) = fs::read_to_string(&file) else { continue };
        assert!(
            !text.contains("// cleanstack:"),
            "{} carries a generator marker",
            file.display()
        );
    }
    let manifest = read("cleanstack.toml");
    assert!(manifest.contains(&format!("template = \"{}\"\n", env!("CARGO_PKG_VERSION"))));
    assert!(manifest.ends_with("framework = \"laravel-rust\"\nstack = \"full\"\nlayout = 2\n"));
    assert!(read("src/http/registry.rs").contains("pub fn web_routes("));
    assert!(read("src/app.rs").contains(".web(routes::web::routes)"));
    assert!(read("Cargo.toml").contains("\"inertia\""));
}

#[test]
fn an_api_project_leaves_the_web_out() {
    let (_parent, root) = new_project_with("shop-api", &["--api"]);
    let read = |file: &str| fs::read_to_string(root.join(file)).unwrap();

    for left_out in [
        "package.json",
        "package-lock.json",
        "vite.config.ts",
        "tsconfig.json",
        "resources",
        "public",
        "src/routes/web.rs",
        "src/http/handlers/users.rs",
        "src/http/handlers/sessions.rs",
        "src/http/middleware/handle_inertia_requests.rs",
        "tests/users.rs",
        ".agents/skills/inertia-frontend",
    ] {
        assert!(!root.join(left_out).exists(), "{left_out} is web-only");
    }
    for kept in [
        "src/routes/docs.rs",
        "src/http/handlers/api/identity/users/handlers.rs",
        "tests/user_broadcasts.rs",
    ] {
        assert!(root.join(kept).is_file(), "{kept} serves the API");
    }
    for file in files(&root) {
        let Ok(text) = fs::read_to_string(&file) else { continue };
        assert!(
            !text
                .lines()
                .any(|line| line.contains("cleanstack:web:") && !line.contains("`cleanstack:web:")),
            "{} keeps a web marker",
            file.display()
        );
    }

    assert!(read("cleanstack.toml").contains("stack = \"api\"\n"));
    let app = read("src/app.rs");
    assert!(app.contains("routing.routes(routes::docs::routes);") && !app.contains("inertia"));
    assert!(!read("Cargo.toml").contains("\"inertia\""));
    assert!(!read("Dockerfile").contains("node:"));
    assert!(!read(".github/workflows/ci.yml").contains("npm"));
    assert!(!read(".env.example").contains("VITE_"));
    assert!(read("README.md").contains("user:token") && !read("README.md").contains("npm"));
    assert!(!read("AGENTS.md").contains("Inertia"));
    assert!(read("tests/openapi.rs").contains("the_docs_are_served_only_on_a_developer_s_machine"));
    assert!(!read("src/http/registry.rs").contains("web_routes"));

    let refused = cleanstack(&root, &["g", "scaffold", "invoice", "-c", "billing", "--inertia"]);
    assert!(!refused.status.success());
    assert!(stderr(&refused).contains("serves only an API"), "{}", stderr(&refused));
    assert!(!root.join("core/domain/src/billing").exists(), "nothing is written");
}

#[test]
fn a_directory_with_files_is_never_overwritten() {
    let parent = tempfile::tempdir().unwrap();
    let shop = parent.path().join("shop");
    fs::create_dir(&shop).unwrap();
    fs::write(shop.join("README.md"), "mine").unwrap();

    for (directory, name) in [(parent.path(), "shop"), (&*shop, ".")] {
        let output = cleanstack(directory, &["new", name]);

        assert!(!output.status.success());
        assert!(
            stderr(&output).contains("`shop` already exists and is not empty (it holds `README.md`)"),
            "{}",
            stderr(&output)
        );
        assert_eq!(files(&shop), [shop.join("README.md")]);
        assert_eq!(fs::read_to_string(shop.join("README.md")).unwrap(), "mine");
    }
}

#[test]
fn an_empty_directory_takes_the_project_from_inside_or_outside() {
    let parent = tempfile::tempdir().unwrap();
    let (shop, other) = (parent.path().join("shop"), parent.path().join("other"));
    fs::create_dir_all(shop.join(".git")).unwrap();
    fs::create_dir(&other).unwrap();

    let here = cleanstack(&shop, &["new", "."]);
    assert!(here.status.success(), "{}", stderr(&here));
    assert!(
        fs::read_to_string(shop.join("Cargo.toml"))
            .unwrap()
            .contains("name = \"shop\"")
    );
    assert!(!shop.join("shop").exists());
    let steps = String::from_utf8_lossy(&here.stdout).into_owned();
    assert!(!steps.contains("cd shop") && !steps.contains("git init"), "{steps}");

    let outside = cleanstack(parent.path(), &["new", "other", "--api"]);
    assert!(outside.status.success(), "{}", stderr(&outside));
    assert!(other.join("Cargo.toml").is_file());
    let steps = String::from_utf8_lossy(&outside.stdout).into_owned();
    assert!(steps.contains("cd other\n  git init\n"), "{steps}");
}

#[test]
fn the_current_directory_must_have_a_package_name() {
    let parent = tempfile::tempdir().unwrap();
    let directory = parent.path().join("My Shop");
    fs::create_dir(&directory).unwrap();

    let output = cleanstack(&directory, &["new", "."]);

    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("this directory's name, `My Shop`"),
        "{}",
        stderr(&output)
    );
    assert!(files(&directory).is_empty());
}

#[test]
fn names_must_be_valid_package_names() {
    let parent = tempfile::tempdir().unwrap();

    for name in ["Shop", "1shop", "shop app"] {
        let output = cleanstack(parent.path(), &["new", name]);
        assert!(!output.status.success(), "{name}");
        assert!(!parent.path().join(name).exists(), "{name}");
    }
}

/// Creates a project, checks it like CI does, grows it, and checks it again. Needs PostgreSQL:
/// the repository's `.env` is used when present, otherwise `DATABASE_URL` from the environment.
#[test]
#[ignore = "creates and compiles a whole project"]
fn a_new_project_passes_its_checks_and_keeps_passing_as_it_grows() {
    passes_its_checks_and_keeps_passing_as_it_grows(&[]);
}

/// The same for an API project (ADR 0006), whose generators make no pages.
#[test]
#[ignore = "creates and compiles a whole project"]
fn a_new_api_project_passes_its_checks_and_keeps_passing_as_it_grows() {
    passes_its_checks_and_keeps_passing_as_it_grows(&["--api"]);
}

fn passes_its_checks_and_keeps_passing_as_it_grows(flags: &[&str]) {
    let api = flags.contains(&"--api");
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../references/laravel-rust");
    let target = std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| workspace.join("target"), PathBuf::from);
    let (_parent, root) = new_project_with("shop", flags);
    if workspace.join(".env").is_file() {
        fs::copy(workspace.join(".env"), root.join(".env")).unwrap();
    }

    let cargo = |args: &[&str]| {
        let status = Command::new(env!("CARGO"))
            .args(args)
            .current_dir(&root)
            .env("CARGO_TARGET_DIR", &target)
            .status()
            .unwrap();
        assert!(status.success(), "cargo {args:?} failed in the new project");
    };

    cargo(&["fmt", "--all", "--check"]);
    cargo(&[
        "clippy",
        "--locked",
        "--workspace",
        "--all-targets",
        "--",
        "-D",
        "warnings",
    ]);
    cargo(&["test", "--workspace"]);

    for args in [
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
        ][..],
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
        let args: Vec<&str> = args
            .iter()
            .copied()
            .filter(|arg| !(api && *arg == "--inertia"))
            .collect();
        let output = cleanstack(&root, &args);
        assert!(output.status.success(), "{args:?}: {}", stderr(&output));
    }

    cargo(&["clippy", "--workspace", "--all-targets", "--", "-D", "warnings"]);
    cargo(&["test", "--workspace"]);
}

#[test]
fn a_new_axum_project_holds_the_foundation_and_records_its_framework() {
    let (_parent, root) = new_project_with("demo-axum", &["--framework", "axum"]);
    let read = |file: &str| fs::read_to_string(root.join(file)).unwrap();

    for kept in [
        "Cargo.toml",
        "src/main.rs",
        "src/lib.rs",
        "src/config.rs",
        "tests/health.rs",
        ".env.example",
        "README.md",
        "README.pt-BR.md",
        "docs/glossary.md",
        "docs/glossary.pt-BR.md",
        "docs/context-map.md",
        "docs/context-map.pt-BR.md",
        "core/infrastructure/src/queue/mod.rs",
        // Realtime broadcasting (phase 4): the broadcast module, the WebSocket
        // handler and their test go into every project; the JS client is web.
        "core/infrastructure/src/broadcast/mod.rs",
        "src/http/handlers/broadcasting.rs",
        "tests/broadcasting.rs",
        "resources/js/realtime.ts",
        "migration/src/lib.rs",
        // The pages and their frontend (phase 3): the adapter, the asset serving,
        // the web handlers and their tests, and the frontend a full-stack project gets.
        "src/http/inertia.rs",
        "src/http/assets.rs",
        "src/http/handlers/web/identity/users/handlers.rs",
        "src/http/handlers/web/identity/users/routes.rs",
        "src/http/handlers/welcome.rs",
        "tests/inertia.rs",
        "package.json",
        "package-lock.json",
        "vite.config.ts",
        "tsconfig.json",
        "resources/js/app.tsx",
        "resources/js/pages/Welcome.tsx",
        "resources/js/pages/Auth/Login.tsx",
        "resources/js/pages/Users/Index.tsx",
        "resources/js/pages/Error.tsx",
        "public/favicon.ico",
    ] {
        assert!(root.join(kept).is_file(), "{kept} is part of the Axum foundation");
    }
    assert!(read("Dockerfile").contains("node:"), "the image builds the frontend");
    assert!(
        !read("Dockerfile").contains("cleanstack:web"),
        "the web markers are stripped"
    );
    assert!(read("Cargo.toml").contains("name = \"demo-axum\""));
    assert!(read("Cargo.toml").contains("axum = { version = \"0.8\", features = [\"ws\"] }"));
    assert!(read("cleanstack.toml").contains("framework = \"axum\""));
    assert!(!read("README.md").contains("{{project}}"));

    // The foundation's user pages are a web unit the registry mounts, and the
    // web routes merge that registry behind their layers.
    assert!(
        read("src/http/registry.rs").contains("web::identity::users::routes::routes()"),
        "the user pages are mounted by the registry"
    );
    assert!(read("src/routes/web.rs").contains(".merge(registry::web_routes())"));

    // Realtime is off by default and documented in both modes' terms: no
    // REVERB_* anywhere, and compose turns it on beside its Redis.
    assert!(read(".env.example").contains("BROADCAST_CONNECTION=log"));
    assert!(!read(".env.example").contains("REVERB_APP"));
    assert!(read("compose.yaml").contains("BROADCAST_CONNECTION: redis"));
    assert!(read("src/routes/web.rs").contains("broadcasting::web"));
    assert!(read("src/routes/api.rs").contains("broadcasting::api"));

    assert!(!root.join("core/domain/src/sales").exists(), "the example stays out");
    assert!(
        read("core/infrastructure/src/queue/mod.rs").contains("cleanstack:jobs:variants:start"),
        "the queue carries the markers sync writes consumer jobs between"
    );

    // The generators work on Axum (ADR 0008, phase 2): the same commands, SeaORM code.
    let output = cleanstack(&root, &["g", "scaffold", "invoice", "-c", "billing", "total:int"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(read("core/infrastructure/src/billing/invoice.rs").contains("SeaOrmInvoiceRepository"));
    assert!(read("docs/glossary.md").contains("## Billing context"));
    assert!(read("docs/context-map.md").contains("`billing.invoice_created`"));

    // Pages generate in a full-stack Axum project (ADR 0008, phase 3): a web unit,
    // the React pages and their test, registered for sync.
    let output = cleanstack(&root, &["g", "scaffold", "parcel", "-c", "shipping", "--inertia"]);
    assert!(output.status.success(), "{}", stderr(&output));
    for generated in [
        "src/http/handlers/web/shipping/parcels/handlers.rs",
        "src/http/handlers/web/shipping/parcels/routes.rs",
        "resources/js/pages/Shipping/Parcels/Index.tsx",
        "resources/js/pages/Shipping/Parcels/Create.tsx",
        "resources/js/pages/Shipping/Parcels/Edit.tsx",
        "tests/parcels_pages.rs",
    ] {
        assert!(root.join(generated).is_file(), "{generated} is generated");
    }
    assert!(read("src/http/registry.rs").contains("pub fn web_routes("));
    assert!(read("src/http/registry.rs").contains("web::shipping::parcels::routes::routes()"));
}

#[test]
fn an_axum_api_project_leaves_the_web_out() {
    let (_parent, root) = new_project_with("demo-axum-api", &["--framework", "axum", "--api"]);
    let read = |file: &str| fs::read_to_string(root.join(file)).unwrap();

    // Strictly API-only, as in the Laravel-Rust reference (ADR 0006): no frontend,
    // no pages' backend, no sessions, CSRF, Inertia or asset serving.
    for left_out in [
        "package.json",
        "package-lock.json",
        "vite.config.ts",
        "tsconfig.json",
        "resources",
        "public",
        "src/routes/web.rs",
        "src/http/inertia.rs",
        "src/http/assets.rs",
        "src/http/csrf.rs",
        "src/http/sessions.rs",
        "src/http/handlers/sessions.rs",
        "src/http/handlers/users.rs",
        "src/http/handlers/welcome.rs",
        "src/http/handlers/web",
        "tests/inertia.rs",
        "tests/csrf.rs",
        "tests/sessions.rs",
    ] {
        assert!(!root.join(left_out).exists(), "{left_out} is web-only");
    }
    for kept in [
        "src/routes/api.rs",
        "src/routes/docs.rs",
        "src/http/handlers/api/identity/users/handlers.rs",
        "tests/health.rs",
        "tests/openapi.rs",
        // Realtime by bearer token is API surface too (phase 4): the module,
        // the handler and the test stay, without their session half.
        "core/infrastructure/src/broadcast/mod.rs",
        "src/http/handlers/broadcasting.rs",
        "tests/broadcasting.rs",
    ] {
        assert!(root.join(kept).is_file(), "{kept} serves the API");
    }
    assert!(read("cleanstack.toml").contains("stack = \"api\"\n"));
    assert!(
        !read("Cargo.toml").contains("tower-sessions"),
        "no session store without pages"
    );
    assert!(!read(".env.example").contains("APP_KEY"), "no session cookie to sign");
    assert!(
        read(".env.example").contains("BROADCAST_CONNECTION=log"),
        "realtime is documented, off by default, in an API project too"
    );
    assert!(!read(".env.example").contains("REVERB_APP"));
    assert!(read("compose.yaml").contains("BROADCAST_CONNECTION: redis"));
    assert!(
        read("src/routes/api.rs").contains("broadcasting::api"),
        "the bearer WebSocket endpoint is mounted"
    );
    assert!(
        !read("tests/broadcasting.rs").contains("log_in"),
        "the broadcasting test's session half stays out"
    );
    assert!(
        !read("src/config.rs").contains("APP_KEY"),
        "src/config.rs keeps APP_KEY with no session cookie to sign"
    );
    // `key:generate` only signs the full-stack session cookie, so wherever the
    // API project still mentions it, the same line says it is full-stack only.
    for file in ["README.md", "README.pt-BR.md", "src/main.rs", "src/console/mod.rs"] {
        for line in read(file).lines() {
            assert!(
                !line.contains("key:generate") || line.contains("full-stack"),
                "{file} mentions key:generate without saying full-stack: {line}"
            );
        }
    }
    assert!(
        !read("src/http/registry.rs").contains("web_routes"),
        "the registry wires only the API"
    );
    // No login route is registered anywhere: POST /login answers 404 (proved
    // against the compiled project by the ignored test below).
    for file in files(&root.join("src")) {
        let Ok(text) = fs::read_to_string(&file) else { continue };
        assert!(
            !text.contains(".route(\"/login\""),
            "{} registers a login route",
            file.display()
        );
        assert!(
            !text.contains("tower_sessions"),
            "{} reaches for the session store",
            file.display()
        );
    }
    let dockerfile = read("Dockerfile");
    assert!(
        !dockerfile.contains("node:"),
        "the image builds without Node: {dockerfile}"
    );
    assert!(!dockerfile.contains("cleanstack:web"), "the web markers are stripped");
    for file in files(&root) {
        let Ok(text) = fs::read_to_string(&file) else { continue };
        assert!(
            !text
                .lines()
                .any(|line| line.contains("cleanstack:web:") && !line.contains("`cleanstack:web:")),
            "{} keeps a web marker",
            file.display()
        );
    }

    let refused = cleanstack(&root, &["g", "scaffold", "invoice", "-c", "billing", "--inertia"]);
    assert!(!refused.status.success());
    assert!(stderr(&refused).contains("serves only an API"), "{}", stderr(&refused));
    assert!(!root.join("core/domain/src/billing").exists(), "nothing is written");
}

/// The generated Axum API project compiles and answers `POST /login` with 404:
/// there is no session login to serve. Slow, so CI runs it apart.
#[test]
#[ignore = "creates and compiles a whole project"]
fn a_new_axum_api_project_answers_404_on_post_login() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../references/axum");
    let target = std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| workspace.join("target"), PathBuf::from);
    let (_parent, root) = new_project_with("demo-axum-api", &["--framework", "axum", "--api"]);

    fs::write(
        root.join("tests/login_is_not_served.rs"),
        "mod support;\n\nuse support::TestApp;\n\n#[tokio::test]\n\
         async fn post_login_is_not_found() {\n    \
         TestApp::without_database(\"testing\")\n        \
         .post(\"/login\", None, serde_json::json!({}))\n        \
         .await\n        .assert_not_found();\n}\n",
    )
    .unwrap();

    let status = Command::new(env!("CARGO"))
        .args(["test", "--test", "login_is_not_served"])
        .current_dir(&root)
        .env("CARGO_TARGET_DIR", &target)
        .status()
        .unwrap();
    assert!(status.success(), "POST /login is not 404 in the generated API project");
}

/// The Axum twin of `a_new_project_passes_its_checks_and_keeps_passing_as_it_grows`
/// (ADR 0008, phase 3): a full-stack project grows with pages (`--inertia` on the
/// resource and the scaffold). Needs PostgreSQL and Redis for the generated suites
/// to run for real: `TEST_DATABASE_URL` and `TEST_REDIS_URL` from the environment,
/// as in the reference itself; without them those suites print that they skip.
#[test]
#[ignore = "creates and compiles a whole project"]
fn a_new_axum_project_passes_its_checks_and_keeps_passing_as_it_grows() {
    axum_passes_its_checks_and_keeps_passing_as_it_grows(false);
}

/// The same for an API-only Axum project (ADR 0006), whose generators make no pages.
#[test]
#[ignore = "creates and compiles a whole project"]
fn a_new_axum_api_project_passes_its_checks_and_keeps_passing_as_it_grows() {
    axum_passes_its_checks_and_keeps_passing_as_it_grows(true);
}

fn axum_passes_its_checks_and_keeps_passing_as_it_grows(api: bool) {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../references/axum");
    let target = std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| workspace.join("target"), PathBuf::from);
    let flags: &[&str] = if api {
        &["--framework", "axum", "--api"]
    } else {
        &["--framework", "axum"]
    };
    let (_parent, root) = new_project_with("shop", flags);

    let cargo = |args: &[&str]| {
        let status = Command::new(env!("CARGO"))
            .args(args)
            .current_dir(&root)
            .env("CARGO_TARGET_DIR", &target)
            .status()
            .unwrap();
        assert!(status.success(), "cargo {args:?} failed in the new Axum project");
    };
    // The frontend checks run only where Node is at hand: the CLI's CI job does
    // not promise it (the reference's own frontend job covers the foundation),
    // so without npm this says so and the Rust checks still run in full.
    let npm = |args: &[&str]| {
        let status = Command::new("npm").args(args).current_dir(&root).status().unwrap();
        assert!(status.success(), "npm {args:?} failed in the new Axum project");
    };
    let frontend = !api
        && Command::new("npm")
            .arg("--version")
            .output()
            .is_ok_and(|output| output.status.success());
    if !api && !frontend {
        eprintln!("skipping the frontend checks: npm is not available on this machine");
    }

    cargo(&["fmt", "--all", "--check"]);
    cargo(&[
        "clippy",
        "--locked",
        "--workspace",
        "--all-targets",
        "--",
        "-D",
        "warnings",
    ]);
    cargo(&["test", "--workspace"]);

    // Installed before growing, as `new` tells the user to: the generators lay
    // the pages they write out with the project's own formatter when it is there.
    if frontend {
        npm(&["ci", "--no-audit", "--no-fund"]);
    }

    for args in [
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
        ][..],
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
        let args: Vec<&str> = args
            .iter()
            .copied()
            .filter(|arg| !(api && *arg == "--inertia"))
            .collect();
        let output = cleanstack(&root, &args);
        assert!(output.status.success(), "{args:?}: {}", stderr(&output));
    }

    cargo(&["clippy", "--workspace", "--all-targets", "--", "-D", "warnings"]);
    cargo(&["test", "--workspace"]);

    // The grown frontend, generated pages included, builds and type-checks.
    if frontend {
        npm(&["run", "build"]);
        npm(&["run", "types:check"]);
    }
}
