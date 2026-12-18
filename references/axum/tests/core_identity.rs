//! The identical core (ADR 0008): `core/domain` and `core/application` are the same files,
//! byte for byte, in this reference and in the Laravel for Rust reference beside it. This test
//! is what keeps that true: change the core in one reference and it fails until the other
//! reference holds the same change.
//!
//! In a generated project there is no sibling reference to compare against — and the core there
//! is only the `identity` foundation, not the whole of it — so the test passes without doing
//! anything. The guarantee belongs to this repository, where both references live side by side,
//! not to a project generated from one of them.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Every file under `root`, by its path relative to `root`, with its bytes.
fn files(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(root: &Path, directory: &Path, found: &mut BTreeMap<PathBuf, Vec<u8>>) {
        let mut entries: Vec<PathBuf> = fs::read_dir(directory)
            .unwrap_or_else(|error| panic!("{}: {error}", directory.display()))
            .map(|entry| entry.unwrap().path())
            .collect();
        entries.sort();
        for entry in entries {
            if entry.is_dir() {
                // Build output is not part of the core, whichever crate it was built from.
                if entry.file_name().is_some_and(|name| name == "target") {
                    continue;
                }
                walk(root, &entry, found);
            } else {
                let relative = entry.strip_prefix(root).unwrap().to_path_buf();
                let bytes = fs::read(&entry).unwrap_or_else(|error| panic!("{}: {error}", entry.display()));
                found.insert(relative, bytes);
            }
        }
    }

    let mut found = BTreeMap::new();
    walk(root, root, &mut found);
    found
}

#[test]
fn the_core_is_identical_in_both_references() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let sibling = here.join("../laravel-rust/core");
    if !sibling.is_dir() {
        return;
    }

    let mut problems = Vec::new();
    for crate_name in ["domain", "application"] {
        let ours = files(&here.join("core").join(crate_name));
        let theirs = files(&sibling.join(crate_name));

        for (path, bytes) in &ours {
            match theirs.get(path) {
                None => problems.push(format!(
                    "core/{crate_name}/{}: only in the Axum reference",
                    path.display()
                )),
                Some(other) if other != bytes => problems.push(format!(
                    "core/{crate_name}/{}: differs between the references",
                    path.display()
                )),
                Some(_) => {}
            }
        }
        for path in theirs.keys() {
            if !ours.contains_key(path) {
                problems.push(format!(
                    "core/{crate_name}/{}: only in the Laravel for Rust reference",
                    path.display()
                ));
            }
        }
    }

    assert!(
        problems.is_empty(),
        "the core must be identical in both references (ADR 0008):\n  {}",
        problems.join("\n  ")
    );
}
