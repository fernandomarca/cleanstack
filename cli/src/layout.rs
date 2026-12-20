//! The layout of the code the CLI generates, recorded in the project's `cleanstack.toml` (ADR 0004). It
//! grows whenever generated code starts expecting something older projects lack, so the CLI never
//! generates code that does not fit: it sends the person to `cleanstack upgrade` instead.

use std::fs;
use std::path::Path;

/// The layout this CLI generates.
pub const CURRENT: u32 = 2;

/// The frameworks this CLI generates for; a project records its own in `framework`.
pub const FRAMEWORKS: [&str; 2] = ["laravel-rust", "axum"];

/// The framework a project is built on (ADR 0008): the generators and `sync` dispatch on it,
/// sharing the core and differing in the infrastructure and HTTP edge they write.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Framework {
    #[default]
    LaravelRust,
    Axum,
}

impl Framework {
    /// The framework recorded in the project's `cleanstack.toml`; a project that records
    /// none predates the second framework and is a Laravel for Rust project. An unknown
    /// recorded framework is refused by [`check`] before anything is generated.
    pub fn of(root: &Path) -> Self {
        match framework(root).as_deref() {
            Some("axum") => Self::Axum,
            _ => Self::LaravelRust,
        }
    }

    /// Its name as `cleanstack.toml` and `--framework` spell it.
    #[cfg(feature = "mcp")]
    pub fn name(self) -> &'static str {
        match self {
            Self::LaravelRust => "laravel-rust",
            Self::Axum => "axum",
        }
    }

    /// Whether the generators write its pages yet: generating Inertia pages on Axum is
    /// the next slice of phase 3 of ADR 0008, and an API-only project has none on
    /// either framework (ADR 0006).
    #[cfg(feature = "mcp")]
    pub fn has_pages(self, root: &Path) -> bool {
        self == Self::LaravelRust && !is_api(root)
    }
}

const FILE: &str = "cleanstack.toml";

/// What changed in each layout, and what an older project does by hand to reach it.
const CHANGES: [(u32, &str); 1] = [(
    2,
    "Aggregates hold their fields in a `<Aggregate>Details` struct, given as `name:type` to `g aggregate` and\n\
     `g scaffold`; their change is `update`/`Updated` (integration event `<aggregate>_updated`).\n\
     Aggregates generated before keep working: give `g resource` their fields (`name:string`).\n\
     Pages (`--inertia`) are units in `src/http/handlers/web/`, registered by `registry::web_routes`:\n\
     call `crate::http::registry::web_routes(route);` in src/routes/web.rs, inside the group with the\n\
     `Authenticate` middleware.\n\
     Date fields need `jiff.workspace = true` in core/domain/Cargo.toml (the CLI adds it).",
)];

/// The project's layout: 1 for a project made before layouts were recorded, `None` without a
/// `cleanstack.toml` (a project the CLI did not create).
pub fn of(root: &Path) -> Result<Option<u32>, String> {
    let Ok(contents) = fs::read_to_string(root.join(FILE)) else {
        return Ok(None);
    };

    match value(&contents, "layout") {
        None => Ok(Some(1)),
        Some(value) => value
            .parse()
            .map(Some)
            .map_err(|_| format!("{FILE}: `layout = {value}` is not a number")),
    }
}

/// Refuses to generate into a project built on a framework this CLI does not know, or whose layout
/// differs from the one it generates. Returns a warning when the layout is unknown.
pub fn check(root: &Path) -> Result<Option<String>, String> {
    let contents = fs::read_to_string(root.join(FILE)).unwrap_or_default();
    if let Some(framework) = value(&contents, "framework") {
        let framework = framework.trim_matches('"');
        if !FRAMEWORKS.contains(&framework) {
            return Err(format!(
                "this project is built on `{framework}`, and this cleanstack generates only for {FRAMEWORKS:?}"
            ));
        }
    }

    match of(root)? {
        Some(layout) if layout < CURRENT => Err(format!(
            "this project has layout {layout} and this cleanstack generates layout {CURRENT}; run `cleanstack upgrade` to see \
             what changed"
        )),
        Some(layout) if layout > CURRENT => Err(format!(
            "this project has layout {layout}, newer than this cleanstack's ({CURRENT}); update cleanstack"
        )),
        Some(_) => Ok(None),
        None => Ok(Some(format!("no {FILE}; generating layout {CURRENT}"))),
    }
}

/// What changed from the project's layout to the current one, for `cleanstack upgrade`.
pub fn changes_since(layout: u32) -> Vec<(u32, &'static str)> {
    CHANGES.into_iter().filter(|(version, _)| *version > layout).collect()
}

/// Records that the project follows the current layout, keeping the rest of `cleanstack.toml`.
pub fn record(root: &Path) -> Result<(), String> {
    let path = root.join(FILE);
    let current = fs::read_to_string(&path).unwrap_or_default();

    let mut lines: Vec<String> = current
        .lines()
        .filter(|line| line.split_once('=').is_none_or(|(key, _)| key.trim() != "layout"))
        .map(str::to_owned)
        .collect();
    lines.push(format!("layout = {CURRENT}"));

    fs::write(&path, lines.join("\n") + "\n").map_err(|error| format!("{FILE}: {error}"))
}

/// Whether the project serves only an API (ADR 0006): `stack = "api"`. A project without `stack`
/// is full stack.
pub fn is_api(root: &Path) -> bool {
    fs::read_to_string(root.join(FILE))
        .ok()
        .and_then(|contents| value(&contents, "stack"))
        .is_some_and(|stack| stack.trim_matches('"') == "api")
}

/// The framework the project records, when it records one.
pub fn framework(root: &Path) -> Option<String> {
    let contents = fs::read_to_string(root.join(FILE)).ok()?;
    value(&contents, "framework").map(|framework| framework.trim_matches('"').to_owned())
}

/// The contents of a new project's `cleanstack.toml`.
pub fn new_project(api: bool, framework: &str) -> String {
    format!(
        "# Written by `cleanstack new` (ADR 0004): the CLI that created this project, its stack (ADR 0006), and\n\
         # the layout of the code it generates. `cleanstack upgrade` explains how to move to a newer layout.\n\
         template = \"{}\"\nframework = \"{}\"\nstack = \"{}\"\nlayout = {CURRENT}\n",
        env!("CARGO_PKG_VERSION"),
        framework,
        if api { "api" } else { "full" }
    )
}

/// The value of `key` in a `cleanstack.toml`, as written.
fn value(contents: &str, key: &str) -> Option<String> {
    contents.lines().find_map(|line| {
        let (name, value) = line.split_once('=')?;
        (name.trim() == key).then(|| value.trim().to_owned())
    })
}
