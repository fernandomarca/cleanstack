//! Guards the boundaries the architecture depends on, so they hold as the code grows.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

/// The core, which never depends on the framework (ADR 0001).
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

            for other in contexts.iter().filter(|other| *other != context) {
                for file in rust_files(&dir) {
                    let source = fs::read_to_string(&file).unwrap();
                    let imports_other = [
                        format!("::{other}::"),
                        format!("crate::{other}"),
                        format!("{other}::{{"),
                    ]
                    .iter()
                    .any(|pattern| source.contains(pattern.as_str()));

                    assert!(!imports_other, "{} reaches into the `{other}` context", file.display());
                }
            }
        }
    }
}
