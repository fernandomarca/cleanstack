//! `cleanstack new`: writes the project template assembled by `build.rs` into a new directory.

use std::fs;
use std::path::Path;
use std::process::Command;

mod template {
    include!(concat!(env!("OUT_DIR"), "/template.rs"));
}

/// The name this repository's files use for the project, replaced by the new project's.
const REFERENCE: &str = "laravel-rust-clean";
const REFERENCE_TITLE: &str = "Laravel Rust Clean";

pub fn project(name: Option<String>) -> Result<(), String> {
    let name = crate::prompt::project_name(name, is_package_name)?;
    let name = name.as_str();
    if !is_package_name(name) {
        return Err(format!(
            "the name `{name}` must start with a lowercase letter and hold only lowercase letters, digits, `-` and `_`"
        ));
    }

    let root = Path::new(name);
    if root.exists() {
        return Err(format!("`{name}` already exists; choose another name or remove it"));
    }

    let title = title(name);
    for (file, contents) in template::FILES {
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).map_err(|error| format!("{file}: {error}"))?;

        let contents = match std::str::from_utf8(contents) {
            Ok(text) => text
                .replace(REFERENCE, name)
                .replace(
                    &format!("APP_NAME=\"{REFERENCE_TITLE}\""),
                    &format!("APP_NAME=\"{title}\""),
                )
                .replace("{{project}}", name)
                .replace("{{reference}}", REFERENCE)
                .into_bytes(),
            Err(_) => contents.to_vec(),
        };
        fs::write(&path, contents).map_err(|error| format!("{file}: {error}"))?;
    }

    // The registries list what this project holds, so they are written for it, not copied...
    let mut plan = crate::plan::Plan::new(root.to_path_buf());
    crate::sync::sync(&mut plan)?;
    plan.apply()?;

    fs::write(root.join("cleanstack.toml"), crate::layout::new_project())
        .map_err(|error| format!("cleanstack.toml: {error}"))?;

    // Skipped code may drop a dependency of the project's own crates: refresh only their entries,
    // keeping every other version, so `--locked` builds (the Dockerfile) work from the start...
    for args in [
        &["update", "--workspace", "--offline", "--quiet"][..],
        &["fmt", "--all"],
    ] {
        let succeeded = Command::new("cargo")
            .args(args)
            .current_dir(root)
            .status()
            .is_ok_and(|status| status.success());
        if !succeeded {
            eprintln!(
                "warning: `cargo {}` did not run; run it in `{name}` before committing",
                args.join(" ")
            );
        }
    }

    println!(
        "Created `{name}` with the foundation and the `identity` context.\n\n\
         Next steps:\n  \
         cd {name}\n  \
         git init\n  \
         docker compose up -d && laravel key:generate && npm install\n  \
         laravel migrate && laravel db:seed && laravel dev\n\n\
         Without the Laravel CLI, run `cargo run -- <command>` in place of `laravel <command>`.\n\n\
         Grow it with `cleanstack g context <context>` and `cleanstack g aggregate <aggregate> -c <context>`.\n\
         Run `npm install` first: the generators format the pages they write with the project's own\n\
         formatter, and without it `npm run check` fails until you run `npm run check:fix`."
    );

    Ok(())
}

fn is_package_name(name: &str) -> bool {
    name.starts_with(|character: char| character.is_ascii_lowercase())
        && name
            .chars()
            .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit() || "-_".contains(character))
}

fn title(name: &str) -> String {
    name.split(['-', '_'])
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut characters = word.chars();
            characters.next().map_or_else(String::new, |first| {
                first.to_ascii_uppercase().to_string() + characters.as_str()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}
