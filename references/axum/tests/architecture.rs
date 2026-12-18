//! Guards the boundaries the architecture depends on, so they hold as the code grows: the
//! core never depends on a framework, SeaORM stays inside `core/infrastructure` (its
//! `ActiveModel` above all), and bounded contexts never import each other.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

/// The core, which never depends on a framework (ADR 0001 and ADR 0008).
const FRAMEWORK_FREE: &[&str] = &["domain", "application"];
const DOMAIN_DEPENDENCIES: [&str; 3] = ["jiff", "thiserror", "uuid"];

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn host_platform() -> String {
    let output = Command::new("rustc").arg("-vV").output().expect("rustc runs");
    let info = String::from_utf8(output.stdout).unwrap();

    info.lines()
        .find_map(|line| line.strip_prefix("host: "))
        .unwrap()
        .to_owned()
}

fn metadata() -> Value {
    let output = Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--format-version",
            "1",
            "--filter-platform",
            &host_platform(),
        ])
        .current_dir(root())
        .output()
        .expect("cargo metadata runs");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

    serde_json::from_slice(&output.stdout).unwrap()
}

/// Every package a workspace crate pulls in, directly or not, by package name.
fn transitive_dependencies(metadata: &Value, krate: &str) -> BTreeSet<String> {
    let names: HashMap<&str, &str> = metadata["packages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|package| (package["id"].as_str().unwrap(), package["name"].as_str().unwrap()))
        .collect();
    let edges: HashMap<&str, Vec<&str>> = metadata["resolve"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|node| {
            let dependencies = node["deps"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|dependency| {
                    dependency["dep_kinds"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|kind| kind["kind"].is_null())
                })
                .map(|dependency| dependency["pkg"].as_str().unwrap())
                .collect();
            (node["id"].as_str().unwrap(), dependencies)
        })
        .collect();

    let start = names
        .iter()
        .find(|(_, name)| **name == krate)
        .map(|(id, _)| *id)
        .unwrap();
    let mut seen = BTreeSet::new();
    let mut stack = vec![start];

    while let Some(id) = stack.pop() {
        for dependency in edges.get(id).into_iter().flatten() {
            if seen.insert(names[dependency].to_owned()) {
                stack.push(dependency);
            }
        }
    }

    seen
}

fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();

    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();

        if path.is_dir() {
            files.extend(rust_files(&path));
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }

    files
}

#[test]
fn the_core_never_depends_on_the_framework_even_indirectly() {
    let metadata = metadata();

    for &krate in FRAMEWORK_FREE {
        let framework: Vec<_> = transitive_dependencies(&metadata, krate)
            .into_iter()
            .filter(|name| name.starts_with("laravel") || name == "infrastructure" || name == "axum")
            .collect();

        assert!(framework.is_empty(), "`{krate}` depends on {framework:?}");
    }
}

#[test]
fn the_domain_uses_only_pure_libraries() {
    let manifest = fs::read_to_string(root().join("core/domain/Cargo.toml")).unwrap();
    let section = manifest.split("[dependencies]").nth(1).unwrap_or_default();
    let dependencies = section.split("\n[").next().unwrap_or_default();

    for line in dependencies
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        let name = line.split(['.', ' ', '=']).next().unwrap();
        assert!(
            DOMAIN_DEPENDENCIES.contains(&name),
            "unexpected domain dependency: {line}"
        );
    }
}

/// The bounded contexts: every module directory of the domain except the shared kernel.
fn contexts() -> Vec<String> {
    fs::read_dir(root().join("core/domain/src"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir())
        .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
        .filter(|name| name != "shared")
        .collect()
}

/// The first name after the root of a core crate in every path of `source`, grouped imports
/// included: `shared` and `identity` in `use domain::{shared::RuleKind, identity::User}`. A glob of
/// a whole crate gives `*`.
fn modules_reached(source: &str) -> BTreeSet<&str> {
    let mut reached = BTreeSet::new();

    for root in [
        "crate::",
        "domain::",
        "application::",
        "infrastructure::",
        "super::super::",
    ] {
        for (start, _) in source.match_indices(root) {
            let before = &source[..start];
            let before = before.strip_suffix("::").unwrap_or(before);
            if before.ends_with(|character: char| character.is_alphanumeric() || character == '_') {
                continue;
            }

            let path = source[start + root.len()..].trim_start_matches("super::");
            match path.strip_prefix('{') {
                Some(group) => reached.extend(group_entries(group).into_iter().map(first_name)),
                None => {
                    reached.insert(first_name(path));
                }
            }
        }
    }

    reached
}

/// The entries of an import group, from after its `{`, without splitting the groups inside it.
fn group_entries(group: &str) -> Vec<&str> {
    let mut entries = Vec::new();
    let (mut depth, mut start) = (0, 0);

    for (index, character) in group.char_indices() {
        match character {
            '{' => depth += 1,
            '}' if depth == 0 => {
                entries.push(&group[start..index]);
                break;
            }
            '}' => depth -= 1,
            ',' if depth == 0 => {
                entries.push(&group[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }

    entries
}

fn first_name(path: &str) -> &str {
    let path = path.trim_start();
    if path.starts_with('*') {
        return "*";
    }
    path.split(|character: char| !character.is_alphanumeric() && character != '_')
        .next()
        .unwrap_or_default()
}

#[test]
fn every_way_to_reach_another_context_is_seen() {
    for source in [
        "use domain::identity::User;",
        "use domain::identity;",
        "use domain::{identity::User, shared::RuleKind};",
        "use domain::{\n    shared::{DomainRule, RuleKind},\n    identity::{Email, User},\n};",
        "use crate::{Actor, identity::GetUser};",
        "use super::super::identity::GetUser;",
        "let user = ::infrastructure::identity::UserModel::first();",
    ] {
        assert!(modules_reached(source).contains("identity"), "missed in `{source}`");
    }
    assert!(modules_reached("use domain::*;").contains("*"));

    for source in [
        "use laravel::domain::identity::User;",
        "use domain::shared::{identity, RuleKind};",
        "use super::identity::Local;",
        "// follows `identity.user_removed`",
    ] {
        assert!(!modules_reached(source).contains("identity"), "wrong in `{source}`");
    }
}

#[test]
fn bounded_contexts_never_import_each_other() {
    let contexts = contexts();
    assert!(
        !contexts.is_empty(),
        "expected at least one bounded context, found none"
    );

    for layer in ["domain", "application", "infrastructure"] {
        for context in &contexts {
            let dir = root().join("core").join(layer).join("src").join(context);

            if !dir.exists() {
                continue;
            }

            for file in rust_files(&dir) {
                let source = fs::read_to_string(&file).unwrap();
                let reached = modules_reached(&source);

                assert!(
                    !reached.contains("*"),
                    "{} imports a whole core crate, every context included",
                    file.display()
                );
                for other in contexts.iter().filter(|other| *other != context) {
                    assert!(
                        !reached.contains(other.as_str()),
                        "{} reaches into the `{other}` context",
                        file.display()
                    );
                }
            }
        }
    }
}

/// Whole words of `source`, the way the template's forbidden-word check splits them.
fn words(source: &str) -> BTreeSet<&str> {
    source
        .split(|character: char| !character.is_alphanumeric() && character != '_')
        .filter(|word| !word.is_empty())
        .collect()
}

#[test]
fn sea_orm_and_its_active_model_stay_inside_the_infrastructure() {
    // The edge holds the infrastructure's `Database` handle and builds adapters from it;
    // the migration crate speaks `sea-orm-migration`, whose name is a different word.
    for dir in ["src", "core/domain/src", "core/application/src", "migration/src"] {
        for file in rust_files(&root().join(dir)) {
            let source = fs::read_to_string(&file).unwrap();
            let found = words(&source);
            for leaked in ["sea_orm", "ActiveModel"] {
                assert!(
                    !found.contains(leaked),
                    "{} names `{leaked}` outside core/infrastructure",
                    file.display()
                );
            }
        }
    }

    // And the edge does not depend on SeaORM directly either: it arrives only through the
    // infrastructure crate. (The workspace dependency table may name it; the app's own
    // dependency list may not.)
    let manifest = fs::read_to_string(root().join("Cargo.toml")).unwrap();
    let section = manifest.split("\n[dependencies]").nth(1).unwrap_or_default();
    let dependencies = section.split("\n[").next().unwrap_or_default();
    for line in dependencies.lines().map(str::trim) {
        assert!(
            !line.starts_with("sea-orm") && !line.starts_with("sea_orm"),
            "the app depends on SeaORM directly: {line}"
        );
    }
}
