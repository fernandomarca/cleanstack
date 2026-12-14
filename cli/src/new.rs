//! `cleanstack new`: writes the project template assembled by `build.rs` into a new directory, full
//! stack or, with `--api`, without the web (ADR 0006).

use std::fs;
use std::path::Path;
use std::process::Command;

mod template {
    include!(concat!(env!("OUT_DIR"), "/template.rs"));
}

/// The name this repository's files use for the project, replaced by the new project's.
const REFERENCE: &str = "laravel-rust-clean";
const REFERENCE_TITLE: &str = "Laravel Rust Clean";
const WEB_START: &str = "cleanstack:web:start";
const WEB_END: &str = "cleanstack:web:end";

pub fn project(name: Option<String>, api: bool) -> Result<(), String> {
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
        if api && template::WEB.contains(file) {
            continue;
        }
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).map_err(|error| format!("{file}: {error}"))?;

        let contents = match std::str::from_utf8(contents) {
            Ok(text) => web_blocks(file, text, api)?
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

    fs::write(root.join("cleanstack.toml"), crate::layout::new_project(api))
        .map_err(|error| format!("cleanstack.toml: {error}"))?;

    // The registries list what this project holds, so they are written for it, not copied...
    let mut plan = crate::plan::Plan::new(root.to_path_buf());
    crate::sync::sync(&mut plan)?;
    plan.apply()?;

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

    if api {
        println!(
            "Created `{name}`, an API without a frontend, with the foundation and the `identity` context.\n\n\
             Next steps:\n  \
             cd {name}\n  \
             git init\n  \
             docker compose up -d && laravel key:generate\n  \
             laravel migrate && laravel db:seed\n  \
             cargo run                  (the web server; `cargo run -- queue:work` in another terminal)\n  \
             laravel user:token test@example.com   (a token for the seeded admin)\n\n\
             Without the Laravel CLI, run `cargo run -- <command>` in place of `laravel <command>`.\n\
             The API's documentation is at http://localhost:8000/docs while APP_ENV=local.\n\n\
             Grow it with `cleanstack g context <context>` and `cleanstack g scaffold <aggregate> -c <context>`."
        );
        return Ok(());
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

/// Keeps the code between web markers in a full-stack project, without the markers; an API project
/// drops it, or puts the stub the start marker names in its place. A quoted mention of a marker,
/// as in documentation, is text.
fn web_blocks(file: &str, text: &str, api: bool) -> Result<String, String> {
    let mut kept = String::with_capacity(text.len());
    let mut inside = false;

    for line in text.split_inclusive('\n') {
        if let Some(rest) = marker(line, WEB_START) {
            inside = true;
            let stub = rest
                .split_whitespace()
                .next()
                .and_then(|word| word.strip_prefix("api="));
            if let (true, Some(stub)) = (api, stub) {
                let (_, contents) = template::API_STUBS
                    .iter()
                    .find(|(name, _)| *name == stub)
                    .ok_or_else(|| format!("{file}: the template names a missing API stub, `{stub}`"))?;
                kept.push_str(contents);
            }
        } else if marker(line, WEB_END).is_some() {
            inside = false;
        } else if !(inside && api) {
            kept.push_str(line);
        }
    }

    Ok(kept)
}

fn marker<'a>(line: &'a str, token: &str) -> Option<&'a str> {
    let (before, rest) = line.split_once(token)?;
    (!before.ends_with('`')).then_some(rest)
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
