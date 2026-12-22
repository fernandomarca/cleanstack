//! `cleanstack mcp` as a client sees it: JSON-RPC messages on stdin and stdout (ADR 0007).
#![cfg(feature = "mcp")]

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};
use tempfile::TempDir;

struct Client {
    server: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
    last_id: u64,
}

impl Client {
    /// A client working in `directory`, after the handshake.
    fn start(directory: &Path) -> Self {
        let mut server = Command::new(env!("CARGO_BIN_EXE_cleanstack"))
            .arg("mcp")
            .current_dir(directory)
            .env_remove("CLAUDE_PROJECT_DIR")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut client = Self {
            input: server.stdin.take(),
            output: BufReader::new(server.stdout.take().unwrap()),
            server,
            last_id: 0,
        };

        let hello = client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "0" },
            }),
        );
        assert_eq!(hello["result"]["serverInfo"]["name"], "cleanstack");
        assert_eq!(hello["result"]["serverInfo"]["version"], env!("CARGO_PKG_VERSION"));
        client.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        client
    }

    fn send(&mut self, message: &Value) {
        writeln!(self.input.as_mut().unwrap(), "{message}").unwrap();
    }

    /// Sends a request and reads the next line, which must be its response: anything else the
    /// server or its child processes print to stdout fails here.
    fn request(&mut self, method: &str, params: Value) -> Value {
        self.last_id += 1;
        self.send(&json!({ "jsonrpc": "2.0", "id": self.last_id, "method": method, "params": params }));

        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        let response: Value =
            serde_json::from_str(&line).unwrap_or_else(|error| panic!("not a protocol message ({error}): {line}"));
        assert_eq!(response["id"], self.last_id, "{response}");
        response
    }

    fn call(&mut self, tool: &str, arguments: Value) -> Value {
        let response = self.request("tools/call", json!({ "name": tool, "arguments": arguments }));
        let result = &response["result"];
        assert_eq!(result["isError"], false, "{tool}: {response}");
        result["structuredContent"].clone()
    }

    /// The message of a call that must be refused.
    fn refusal(&mut self, tool: &str, arguments: Value) -> String {
        let response = self.request("tools/call", json!({ "name": tool, "arguments": arguments }));
        assert_ne!(response["result"]["isError"], false, "{tool}: {response}");
        response.to_string()
    }

    /// Closes stdin, as a client does, and checks that the server ends by itself.
    fn close(mut self) {
        drop(self.input.take());
        assert!(self.server.wait().unwrap().success());
    }
}

fn new_project(name: &str, flags: &[&str]) -> TempDir {
    let parent = tempfile::tempdir().unwrap();
    command_line(parent.path(), &[&["new", name], flags].concat());
    parent
}

fn command_line(directory: &Path, args: &[&str]) {
    let output = Command::new(env!("CARGO_BIN_EXE_cleanstack"))
        .args(args)
        .current_dir(directory)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Every file and its contents; a migration's timestamp is left out of its name.
fn contents(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn collect(root: &Path, directory: &Path, found: &mut BTreeMap<String, Vec<u8>>) {
        for entry in fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                collect(root, &path, found);
                continue;
            }
            let file = path.strip_prefix(root).unwrap().to_string_lossy().into_owned();
            let file = match file.strip_prefix("database/migrations/") {
                Some(migration) => migration
                    .trim_start_matches(|character: char| character.is_ascii_digit() || character == '_')
                    .to_owned(),
                None => file,
            };
            found.insert(file, fs::read(&path).unwrap());
        }
    }

    let mut found = BTreeMap::new();
    collect(root, root, &mut found);
    found
}

fn find<'a>(list: &'a Value, key: &str, value: &str) -> &'a Value {
    list.as_array()
        .unwrap()
        .iter()
        .find(|item| item[key] == value)
        .unwrap_or_else(|| panic!("no {key} `{value}` in {list}"))
}

#[test]
fn the_tools_are_listed_and_the_read_only_ones_say_so() {
    let directory = tempfile::tempdir().unwrap();
    let mut client = Client::start(directory.path());

    let response = client.request("tools/list", json!({}));
    let tools = response["result"]["tools"].as_array().unwrap();
    let names = |read_only: bool| -> Vec<&str> {
        let mut names: Vec<&str> = tools
            .iter()
            .filter(|tool| tool["annotations"]["readOnlyHint"] == read_only)
            .map(|tool| tool["name"].as_str().unwrap())
            .collect();
        names.sort_unstable();
        names
    };

    assert_eq!(names(true), ["describe_project", "upgrade_notes"]);
    assert_eq!(
        names(false),
        [
            "aggregate",
            "consumer",
            "context",
            "event",
            "new_project",
            "resource",
            "scaffold",
            "sync",
            "use_case"
        ]
    );
    let scaffold = &find(&response["result"]["tools"], "name", "scaffold")["inputSchema"];
    assert_eq!(scaffold["required"], json!(["name", "context"]), "{scaffold}");
    client.close();
}

#[test]
fn an_agent_creates_a_project_grows_it_and_sees_what_it_holds() {
    let parent = tempfile::tempdir().unwrap();
    let mut client = Client::start(parent.path());

    let refused = client.refusal("describe_project", json!({}));
    assert!(refused.contains("there is no cleanstack project at"), "{refused}");

    let created = client.call("new_project", json!({ "name": "shop" }));
    assert_eq!(created["created"], json!(["shop/"]));
    assert!(parent.path().join("shop/core/domain/Cargo.toml").is_file());
    assert!(
        client
            .refusal("new_project", json!({ "name": "shop" }))
            .contains("already exists")
    );

    client.call(
        "scaffold",
        json!({ "root": "shop", "name": "invoice", "context": "billing", "fields": ["number", "due_on:date?"] }),
    );
    client.call("context", json!({ "root": "shop", "name": "shipping" }));
    client.call(
        "consumer",
        json!({ "root": "shop", "context": "shipping", "on": "billing.invoice_created" }),
    );
    fs::write(
        parent.path().join("shop/core/domain/src/billing/money.rs"),
        "pub struct Money(i64);\n",
    )
    .unwrap();

    // Found from any directory inside the project...
    let project = client.call("describe_project", json!({ "root": "shop/core" }));
    assert_eq!(project["framework"], "laravel-rust");
    assert_eq!(project["stack"], "full");
    assert!(
        project["capabilities"]
            .as_array()
            .unwrap()
            .iter()
            .any(|capability| capability == "inertia"),
        "a full-stack Laravel for Rust project has pages: {}",
        project["capabilities"]
    );
    assert_eq!(project["layout"], project["current_layout"]);

    let billing = find(&project["contexts"], "name", "billing");
    let invoice = find(&billing["aggregates"], "name", "Invoice");
    assert_eq!(invoice["fields"], json!(["number:string", "due_on:date?"]));
    assert_eq!(billing["other_files"], json!(["core/domain/src/billing/money.rs"]));
    let event = find(&billing["events"], "type", "billing.invoice_created");
    assert_eq!(event["consumers"], json!(["shipping"]));

    // `identity` was written by hand: its aggregate is listed, with the file to read...
    let identity = find(&project["contexts"], "name", "identity");
    assert_eq!(
        identity["aggregates"],
        json!([{ "name": "User", "fields": null, "file": "core/domain/src/identity/user.rs" }])
    );
    assert_eq!(
        find(&identity["events"], "type", "identity.user_removed")["consumers"],
        json!([])
    );
    client.close();
}

#[test]
fn an_agent_in_an_empty_directory_creates_the_project_there() {
    let parent = tempfile::tempdir().unwrap();
    let shop = parent.path().join("shop");
    fs::create_dir_all(shop.join(".claude")).unwrap();
    let mut client = Client::start(&shop);

    let created = client.call("new_project", json!({ "name": "." }));
    assert_eq!(created["created"], json!(["./"]));
    assert!(shop.join("core/domain/Cargo.toml").is_file());
    assert_eq!(client.call("describe_project", json!({}))["stack"], "full");
    client.close();
}

#[test]
fn tools_write_what_the_command_line_writes() {
    let (by_agent, by_hand) = (new_project("shop", &[]), new_project("shop", &[]));
    let (by_agent, by_hand) = (by_agent.path().join("shop"), by_hand.path().join("shop"));
    let mut client = Client::start(&by_agent);

    for (tool, arguments, args) in [
        (
            "scaffold",
            json!({ "name": "invoice", "context": "billing", "fields": ["number", "total:int"], "inertia": true }),
            "g scaffold invoice -c billing number total:int --inertia",
        ),
        (
            "aggregate",
            json!({ "name": "parcel", "context": "shipping", "events": "none" }),
            "g aggregate parcel -c shipping --events none",
        ),
        (
            "resource",
            json!({ "name": "parcel", "context": "shipping", "flat": true }),
            "g resource parcel -c shipping --flat",
        ),
        ("context", json!({ "name": "support" }), "g context support"),
        (
            "use_case",
            json!({ "name": "find_invoices", "context": "billing", "query": true }),
            "g use-case find_invoices -c billing --query",
        ),
        (
            "event",
            json!({ "name": "invoice_paid", "context": "billing" }),
            "g event invoice_paid -c billing",
        ),
        (
            "event",
            json!({ "name": "invoice_paid", "context": "billing", "version": 2 }),
            "g event invoice_paid -c billing --version 2",
        ),
        (
            "consumer",
            json!({ "context": "support", "on": "billing.invoice_paid", "version": 2 }),
            "g consumer support --on billing.invoice_paid --version 2",
        ),
        ("sync", json!({}), "sync"),
    ] {
        client.call(tool, arguments);
        command_line(&by_hand, &args.split(' ').collect::<Vec<_>>());
    }

    let (agent, hand) = (contents(&by_agent), contents(&by_hand));
    assert_eq!(agent.keys().collect::<Vec<_>>(), hand.keys().collect::<Vec<_>>());
    for (file, contents) in &agent {
        assert!(contents == &hand[file], "{file} differs");
    }
    client.close();
}

#[test]
fn tools_keep_the_rules_of_the_command_line() {
    let parent = new_project("shop-api", &["--api"]);
    let root = parent.path().join("shop-api");
    let mut client = Client::start(&root);
    let before = contents(&root);

    let preview = client.call(
        "scaffold",
        json!({ "name": "invoice", "context": "billing", "dry_run": true }),
    );
    assert_eq!(preview["dry_run"], true);
    assert!(
        preview["created"]
            .as_array()
            .unwrap()
            .contains(&json!("core/domain/src/billing/invoice.rs"))
    );

    for (arguments, message) in [
        (
            json!({ "name": "invoice", "context": "billing", "inertia": true }),
            "serves only an API",
        ),
        (
            json!({ "name": "invoice", "context": "billing", "fields": ["total:money"] }),
            "unknown type `money`",
        ),
        (
            json!({ "name": "invoice", "context": "billing", "pages": true }),
            "unknown field `pages`",
        ),
    ] {
        let refused = client.refusal("scaffold", arguments);
        assert!(refused.contains(message), "{refused}");
    }
    assert!(contents(&root) == before, "nothing is written");

    assert_eq!(client.call("describe_project", json!({}))["stack"], "api");
    assert_eq!(client.call("upgrade_notes", json!({}))["changes"], json!([]));

    fs::write(root.join("cleanstack.toml"), "stack = \"api\"\nlayout = 1\n").unwrap();
    let refused = client.refusal("context", json!({ "name": "billing" }));
    assert!(refused.contains("layout 1"), "{refused}");
    assert_eq!(client.call("upgrade_notes", json!({}))["changes"][0]["layout"], 2);
    client.close();
}

#[test]
fn an_axum_project_reports_its_framework_and_generates_through_the_tools() {
    let parent = new_project("shop", &["--framework", "axum", "--api"]);
    let root = parent.path().join("shop");
    let mut client = Client::start(&root);

    let project = client.call("describe_project", json!({}));
    assert_eq!(project["framework"], "axum");
    assert_eq!(project["stack"], "api");
    let capabilities = project["capabilities"].as_array().unwrap();
    assert!(capabilities.iter().any(|capability| capability == "scaffold"));
    assert!(
        !capabilities.iter().any(|capability| capability == "inertia"),
        "an API project has no pages: {}",
        project["capabilities"]
    );

    let outcome = client.call(
        "scaffold",
        json!({ "name": "invoice", "context": "billing", "fields": ["number", "total:int"] }),
    );
    assert!(
        outcome["next_steps"].as_str().unwrap().contains("cargo run -- migrate"),
        "{}",
        outcome["next_steps"]
    );
    assert!(
        fs::read_to_string(root.join("core/infrastructure/src/billing/invoice.rs"))
            .unwrap()
            .contains("SeaOrmInvoiceRepository")
    );

    let refused = client.refusal(
        "scaffold",
        json!({ "name": "parcel", "context": "shipping", "inertia": true }),
    );
    assert!(refused.contains("serves only an API"), "{refused}");
    client.close();
}

#[test]
fn an_axum_full_stack_project_reports_inertia_and_generates_pages_through_the_tools() {
    let parent = new_project("shop", &["--framework", "axum"]);
    let root = parent.path().join("shop");
    let mut client = Client::start(&root);

    let project = client.call("describe_project", json!({}));
    assert_eq!(project["framework"], "axum");
    assert_eq!(project["stack"], "full");
    let capabilities = project["capabilities"].as_array().unwrap();
    assert!(
        capabilities.iter().any(|capability| capability == "inertia"),
        "a full-stack Axum project has pages: {}",
        project["capabilities"]
    );

    client.call(
        "scaffold",
        json!({ "name": "invoice", "context": "billing", "fields": ["number"], "inertia": true }),
    );
    for generated in [
        "src/http/handlers/web/billing/invoices/routes.rs",
        "resources/js/pages/Billing/Invoices/Index.tsx",
        "tests/invoices_pages.rs",
    ] {
        assert!(root.join(generated).is_file(), "{generated} is generated");
    }
    client.close();
}
