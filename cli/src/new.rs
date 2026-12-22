//! `cleanstack new`: writes the project template assembled by `build.rs` into a new or empty directory, full
//! stack or, with `--api`, without the web (ADR 0006), on Laravel for Rust by default or on Axum
//! with `--framework axum` (ADR 0008).

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::actions::Outcome;

mod template {
    include!(concat!(env!("OUT_DIR"), "/template.rs"));
}

/// One framework's template, as `build.rs` assembled it, and the names its reference uses for
/// the project, replaced by the new project's.
struct Template {
    files: &'static [(&'static str, &'static [u8])],
    web: &'static [&'static str],
    api_stubs: &'static [(&'static str, &'static str)],
    reference: &'static str,
    reference_title: &'static str,
}

fn template(framework: &str) -> Result<Template, String> {
    Ok(match framework {
        "laravel-rust" => Template {
            files: template::laravel_rust::FILES,
            web: template::laravel_rust::WEB,
            api_stubs: template::laravel_rust::API_STUBS,
            reference: "laravel-rust-clean",
            reference_title: "Laravel Rust Clean",
        },
        "axum" => Template {
            files: template::axum::FILES,
            web: template::axum::WEB,
            api_stubs: template::axum::API_STUBS,
            reference: "axum-clean",
            reference_title: "Axum Clean",
        },
        other => {
            return Err(format!(
                "unknown framework `{other}`; this cleanstack generates for {:?}",
                crate::layout::FRAMEWORKS
            ));
        }
    })
}
const WEB_START: &str = "cleanstack:web:start";
const WEB_END: &str = "cleanstack:web:end";

/// The name that stands for the directory the command runs in.
pub const HERE: &str = ".";
/// What version control, editors and agents leave in a directory before it holds a project. The
/// template writes none of them.
const LEFT_BY_TOOLS: [&str; 7] = [".DS_Store", ".claude", ".git", ".idea", ".mcp.json", ".vscode", ".zed"];

/// Creates the project `name` inside `parent`, or in `parent` itself, named after it, when `name`
/// is `.`. A directory that exists must be empty, so nothing is overwritten.
pub fn project(parent: &Path, name: &str, api: bool, framework: &str) -> Result<Outcome, String> {
    let template = template(framework)?;
    let here = name == HERE;
    let root = &if here {
        fs::canonicalize(parent.join(HERE)).map_err(|error| format!("{}: {error}", parent.display()))?
    } else {
        parent.join(name)
    };
    let directory = root.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let name = if here { directory.as_str() } else { name };
    if !is_package_name(name) {
        let source = if here { "this directory's name, " } else { "the name " };
        return Err(format!(
            "{source}`{name}`{} must start with a lowercase letter and hold only lowercase letters, digits, `-` and `_`",
            if here { ", names the project, so it" } else { "" }
        ));
    }
    check_vacant(root, name)?;

    let title = title(name);
    for (file, contents) in template.files {
        if api && template.web.contains(file) {
            continue;
        }
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).map_err(|error| format!("{file}: {error}"))?;

        let contents = match std::str::from_utf8(contents) {
            Ok(text) => web_blocks(&template, file, text, api)?
                .replace(template.reference, name)
                .replace(
                    &format!("APP_NAME=\"{}\"", template.reference_title),
                    &format!("APP_NAME=\"{title}\""),
                )
                .replace("{{project}}", name)
                .replace("{{reference}}", template.reference)
                .into_bytes(),
            Err(_) => contents.to_vec(),
        };
        fs::write(&path, contents).map_err(|error| format!("{file}: {error}"))?;
    }

    fs::write(root.join("cleanstack.toml"), crate::layout::new_project(api, framework))
        .map_err(|error| format!("cleanstack.toml: {error}"))?;

    // The registries list what this project holds, so they are written for it, not copied:
    // `sync` rewrites them from the folders, on either framework (ADR 0008).
    let mut plan = crate::plan::Plan::new(root.to_path_buf());
    crate::sync::sync(&mut plan)?;
    let mut warnings = plan.apply()?;

    // Skipped code may drop a dependency of the project's own crates: refresh only their entries,
    // keeping every other version, so `--locked` builds (the Dockerfile) work from the start...
    for args in [
        &["update", "--workspace", "--offline", "--quiet"][..],
        &["fmt", "--all"],
    ] {
        let succeeded = Command::new("cargo")
            .args(args)
            .current_dir(root)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
        if !succeeded {
            warnings.push(format!(
                "`cargo {}` did not run; run it in `{name}` before committing",
                args.join(" ")
            ));
        }
    }

    let enter = if here { String::new() } else { format!("cd {name}\n  ") };
    let version = if root.join(".git").exists() { "" } else { "git init\n  " };
    let next_steps = if framework == "axum" {
        // A full-stack project starts with the Inertia pages and their frontend; an
        // `--api` one is strictly API-only — no pages, no sessions, no Node (ADR 0006).
        let pages = if api {
            "no pages and no sessions: strictly the API"
        } else {
            "session login and logout, and the Inertia pages (Welcome, Login, Users) with their React frontend"
        };
        // Only a full-stack project signs a session cookie, so only it generates a key.
        let key = if api { "" } else { " && cargo run -- key:generate" };
        let grow = if api {
            "Grow it with `cleanstack g context <context>` and `cleanstack g scaffold \
             <aggregate> -c <context>`; generating pages (`--inertia`) needs a full-stack project."
        } else {
            "Grow it with `cleanstack g context <context>` and `cleanstack g scaffold \
             <aggregate> -c <context> --inertia` for its pages too."
        };
        let frontend = if api {
            String::new()
        } else {
            "npm install && npm run build   (the frontend the Axum edge serves from public/build;\n  \
             npm run dev instead, for Vite with HMR beside the server and the queue)\n  "
                .to_owned()
        };
        format!(
            "Created `{name}` on Axum (ADR 0008): the `identity` context over HTTP — users, \
             bearer tokens, OpenAPI at `/docs` while APP_ENV=local, {pages} — on the same core a Laravel \
             for Rust project gets.\n\n\
             Next steps:\n  \
             {enter}{version}\
             cp .env.example .env{key} && docker compose up -d\n  \
             cargo run -- migrate && cargo run -- db:seed\n  \
             {frontend}\
             cargo run                  (http://127.0.0.1:8000, /api/health and /docs)\n  \
             cargo run -- queue:work    (in another terminal; schedule:work beside it)\n  \
             cargo run -- user:token test@example.com   (a token for the seeded admin)\n\n\
             Without `DATABASE_URL` the application still answers health and version; the \
             routes that need the database answer 503.\n\
             {grow}"
        )
    } else if api {
        format!(
            "Created `{name}`, an API without a frontend, with the foundation and the `identity` context.\n\n\
             Next steps:\n  \
             {enter}{version}\
             docker compose up -d && laravel key:generate\n  \
             laravel migrate && laravel db:seed\n  \
             cargo run                  (the web server; `cargo run -- queue:work` in another terminal)\n  \
             laravel user:token test@example.com   (a token for the seeded admin)\n\n\
             Without the Laravel CLI, run `cargo run -- <command>` in place of `laravel <command>`.\n\
             The API's documentation is at http://localhost:8000/docs while APP_ENV=local.\n\n\
             Grow it with `cleanstack g context <context>` and `cleanstack g scaffold <aggregate> -c <context>`."
        )
    } else {
        format!(
            "Created `{name}` with the foundation and the `identity` context.\n\n\
         Next steps:\n  \
         {enter}{version}\
         docker compose up -d && laravel key:generate && npm install\n  \
         laravel migrate && laravel db:seed && laravel dev\n\n\
         Without the Laravel CLI, run `cargo run -- <command>` in place of `laravel <command>`.\n\n\
         Grow it with `cleanstack g context <context>` and `cleanstack g aggregate <aggregate> -c <context>`.\n\
         Run `npm install` first: the generators format the pages they write with the project's own\n\
         formatter, and without it `npm run check` fails until you run `npm run check:fix`."
        )
    };

    Ok(Outcome {
        root: root.clone(),
        created: vec![if here { "./".to_owned() } else { format!("{name}/") }],
        updated: Vec::new(),
        warnings,
        next_steps,
        dry_run: false,
    })
}

/// Refuses a directory that holds anything a person wrote.
fn check_vacant(root: &Path, name: &str) -> Result<(), String> {
    if !root.exists() {
        return Ok(());
    }

    let mut found: Vec<String> = fs::read_dir(root)
        .map_err(|error| format!("`{name}` already exists and is not a directory to create a project in: {error}"))?
        .map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().into_owned()))
        .collect::<Result<_, _>>()
        .map_err(|error| format!("{name}: {error}"))?;
    found.retain(|entry| !LEFT_BY_TOOLS.contains(&entry.as_str()));
    found.sort();

    match found.first() {
        None => Ok(()),
        Some(first) => Err(format!(
            "`{name}` already exists and is not empty (it holds `{first}`); choose another name or an empty directory"
        )),
    }
}

/// Keeps the code between web markers in a full-stack project, without the markers; an API project
/// drops it, or puts the stub the start marker names in its place. A quoted mention of a marker,
/// as in documentation, is text.
fn web_blocks(template: &Template, file: &str, text: &str, api: bool) -> Result<String, String> {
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
                let (_, contents) = template
                    .api_stubs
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

pub fn is_package_name(name: &str) -> bool {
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
