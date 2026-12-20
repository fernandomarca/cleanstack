//! The frontend build, served by the Axum edge itself (ADR 0008 phase 3):
//! `npm run build` writes hashed assets and a Vite manifest under
//! `public/build`, the shell a first Inertia visit answers with references
//! the entry (and preloads the page chunk), and `/build/*` serves the files
//! — the way Laravel serves `public/build`, with no CDN and no extra process
//! in production. In development `npm run dev:vite` leaves `public/hot`
//! naming the Vite origin and the shell points at it instead, so HMR works
//! against the same pages. Without either — a fresh checkout that never
//! built the frontend — the shell stays minimal and the page object alone
//! answers, as it did before the frontend landed. No Echo/realtime and no
//! SSR yet: both are phase 4, recorded where the pages diverge.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use axum::extract::Path as UrlPath;
use axum::http::StatusCode;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::response::{IntoResponse, Response};
use serde_json::Value;

use crate::http::errors::HttpError;

/// The entry the build is made from, as the manifest keys it.
const ENTRY: &str = "resources/js/app.tsx";

/// Where `public/` may live: beside the working directory the server runs
/// from (the project root, in production and in development alike) and
/// beside this crate, for the test suites.
fn public_dirs() -> Vec<PathBuf> {
    vec![
        PathBuf::from("public"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("public"),
    ]
}

/// The Vite manifest's bytes, when a frontend build exists: the Inertia
/// asset version hashes them, so a deploy that changes the assets changes
/// the version and stale clients reload.
pub fn manifest_bytes() -> Option<Vec<u8>> {
    for public in public_dirs() {
        for manifest in [
            public.join("build/.vite/manifest.json"),
            public.join("build/manifest.json"),
        ] {
            if let Ok(bytes) = std::fs::read(&manifest) {
                return Some(bytes);
            }
        }
    }
    None
}

/// The tags the shell's `<head>` carries for `component`: the Vite dev
/// server's client and entry while `public/hot` exists, else the built
/// entry, its styles and the page chunk's preloads from the manifest, else
/// nothing — the minimal shell.
pub fn head_tags(component: &str) -> String {
    for public in public_dirs() {
        if let Ok(origin) = std::fs::read_to_string(public.join("hot"))
            && let Some(tags) = hot_tags(origin.trim())
        {
            return tags;
        }
    }
    manifest_bytes()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|manifest| manifest_tags(&manifest, component))
        .unwrap_or_default()
}

/// The dev tags for a Vite origin: the React refresh preamble the plugin
/// needs when no `index.html` carries it (Laravel's `vite_react_refresh()`),
/// the HMR client, and the entry — all under the `/build/` base the Vite
/// config sets, which the dev server honours too. An origin that is not a
/// plain `http(s)` origin names no dev server here.
fn hot_tags(origin: &str) -> Option<String> {
    let origin = origin.trim_end_matches('/');
    if !(origin.starts_with("http://") || origin.starts_with("https://"))
        || origin
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>'))
    {
        return None;
    }
    Some(format!(
        "<script type=\"module\">\n\
         import RefreshRuntime from \"{origin}/build/@react-refresh\";\n\
         RefreshRuntime.injectIntoGlobalHook(window);\n\
         window.$RefreshReg$ = () => {{}};\n\
         window.$RefreshSig$ = () => (type) => type;\n\
         window.__vite_plugin_react_preamble_installed__ = true;\n\
         </script>\n\
         <script type=\"module\" src=\"{origin}/build/@vite/client\"></script>\n\
         <script type=\"module\" src=\"{origin}/build/{ENTRY}\"></script>\n"
    ))
}

/// The production tags from the manifest: the entry's styles (and its
/// imports'), a `modulepreload` for every chunk the entry and the page
/// import, the page chunk itself, and the entry as a module script — what
/// Laravel's `vite()` helper emits for the same manifest. `None` when the
/// manifest has no entry to serve.
fn manifest_tags(manifest: &Value, component: &str) -> Option<String> {
    let entry = manifest.get(ENTRY)?;
    let entry_file = safe_asset_path(entry.get("file")?.as_str()?)?;

    let mut styles: Vec<String> = Vec::new();
    let mut preloads: Vec<String> = Vec::new();
    let mut visited: HashSet<String> = HashSet::new();
    collect(manifest, ENTRY, &mut visited, &mut styles, &mut preloads);
    let page_key = format!("resources/js/pages/{component}.tsx");
    if let Some(page) = manifest.get(&page_key) {
        if let Some(file) = page.get("file").and_then(Value::as_str).and_then(safe_asset_path)
            && file != entry_file
            && !preloads.contains(&file)
        {
            preloads.push(file);
        }
        collect(manifest, &page_key, &mut visited, &mut styles, &mut preloads);
    }
    preloads.retain(|file| file != &entry_file);

    let mut tags = String::new();
    for style in &styles {
        tags.push_str(&format!(
            "<link rel=\"stylesheet\" href=\"/build/{}\">\n",
            escape_attribute(style)
        ));
    }
    for preload in &preloads {
        tags.push_str(&format!(
            "<link rel=\"modulepreload\" href=\"/build/{}\">\n",
            escape_attribute(preload)
        ));
    }
    tags.push_str(&format!(
        "<script type=\"module\" src=\"/build/{}\"></script>\n",
        escape_attribute(&entry_file)
    ));
    Some(tags)
}

/// Walks a manifest chunk and its imports, gathering styles and chunk files
/// once each, in the order the browser wants them.
fn collect(
    manifest: &Value,
    key: &str,
    visited: &mut HashSet<String>,
    styles: &mut Vec<String>,
    preloads: &mut Vec<String>,
) {
    if !visited.insert(key.to_owned()) {
        return;
    }
    let Some(chunk) = manifest.get(key) else {
        return;
    };
    if let Some(css) = chunk.get("css").and_then(Value::as_array) {
        for style in css.iter().filter_map(Value::as_str).filter_map(safe_asset_path) {
            if !styles.contains(&style) {
                styles.push(style);
            }
        }
    }
    if key != ENTRY
        && let Some(file) = chunk.get("file").and_then(Value::as_str).and_then(safe_asset_path)
        && !preloads.contains(&file)
    {
        preloads.push(file);
    }
    if let Some(imports) = chunk.get("imports").and_then(Value::as_array) {
        for import in imports.iter().filter_map(Value::as_str) {
            collect(manifest, import, visited, styles, preloads);
        }
    }
}

/// A manifest path the shell may reference: relative, inside the build, and
/// nothing that could climb out of it.
fn safe_asset_path(path: &str) -> Option<String> {
    let path = path.trim_start_matches("./");
    if path.is_empty()
        || path.starts_with('/')
        || path.contains('\\')
        || Path::new(path)
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return None;
    }
    Some(path.to_owned())
}

fn escape_attribute(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Serves one built asset under `/build/*`: the hashed files Vite wrote,
/// immutable in the browser's cache, the manifest itself uncached so a
/// deploy is seen at once. Anything outside `public/build` — a traversal,
/// a missing file — is the same `404` an unknown route answers.
pub async fn build_file(UrlPath(path): UrlPath<String>) -> Response {
    for public in public_dirs() {
        if let Some(file) = resolve_inside(&public.join("build"), &path)
            && let Ok(bytes) = std::fs::read(&file)
        {
            let cache = if path.starts_with("assets/") {
                "public, max-age=31536000, immutable"
            } else {
                "no-cache"
            };
            return ([(CONTENT_TYPE, content_type(&file)), (CACHE_CONTROL, cache)], bytes).into_response();
        }
    }
    not_found()
}

/// The favicon the shell names, from `public/` beside the build.
pub async fn favicon() -> Response {
    for public in public_dirs() {
        if let Ok(bytes) = std::fs::read(public.join("favicon.ico")) {
            return (
                [(CONTENT_TYPE, "image/x-icon"), (CACHE_CONTROL, "public, max-age=86400")],
                bytes,
            )
                .into_response();
        }
    }
    not_found()
}

fn not_found() -> Response {
    HttpError::Message {
        status: StatusCode::NOT_FOUND,
        message: "Not Found".to_owned(),
    }
    .into_response()
}

/// `path` resolved inside `root`, or `None` when it names anything else: a
/// traversal, an absolute path, a symlink out of the build, a directory, or
/// a file that is not there.
fn resolve_inside(root: &Path, path: &str) -> Option<PathBuf> {
    let relative = safe_asset_path(path)?;
    let root = root.canonicalize().ok()?;
    let file = root.join(relative).canonicalize().ok()?;
    (file.starts_with(&root) && file.is_file()).then_some(file)
}

/// The content type an asset is served as, by extension: what Vite emits
/// (scripts, styles, maps, fonts, images), octet-stream for the rest.
fn content_type(file: &Path) -> &'static str {
    match file.extension().and_then(|extension| extension.to_str()) {
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json" | "map") => "application/json; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("ico") => "image/x-icon",
        Some("woff") => "font/woff",
        Some("woff2") => "font/woff2",
        Some("txt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn manifest() -> Value {
        json!({
            "resources/js/app.tsx": {
                "file": "assets/app-abc.js",
                "isEntry": true,
                "imports": ["_runtime.js"],
                "dynamicImports": ["resources/js/pages/Welcome.tsx"],
                "css": ["assets/app-abc.css"]
            },
            "_runtime.js": { "file": "assets/runtime-def.js" },
            "resources/js/pages/Welcome.tsx": {
                "file": "assets/Welcome-ghi.js",
                "isDynamicEntry": true,
                "imports": ["resources/js/app.tsx", "_jsx.js"]
            },
            "_jsx.js": { "file": "assets/jsx-jkl.js", "imports": ["_runtime.js"] }
        })
    }

    #[test]
    fn the_manifest_tags_carry_the_entry_styles_and_page_preload() {
        let tags = manifest_tags(&manifest(), "Welcome").expect("the entry is there");
        assert!(
            tags.contains("<link rel=\"stylesheet\" href=\"/build/assets/app-abc.css\">"),
            "{tags}"
        );
        assert!(
            tags.contains("<link rel=\"modulepreload\" href=\"/build/assets/Welcome-ghi.js\">"),
            "{tags}"
        );
        assert!(
            tags.contains("<link rel=\"modulepreload\" href=\"/build/assets/runtime-def.js\">"),
            "{tags}"
        );
        assert!(
            tags.contains("<link rel=\"modulepreload\" href=\"/build/assets/jsx-jkl.js\">"),
            "{tags}"
        );
        assert!(
            tags.contains("<script type=\"module\" src=\"/build/assets/app-abc.js\"></script>"),
            "{tags}"
        );
        assert!(
            !tags.contains("modulepreload\" href=\"/build/assets/app-abc.js\""),
            "the entry is not preloaded: {tags}"
        );
    }

    #[test]
    fn a_manifest_without_the_entry_serves_no_tags() {
        assert!(manifest_tags(&json!({}), "Welcome").is_none());
        let tags = manifest_tags(&manifest(), "Users/Index").expect("an unknown page still gets the entry");
        assert!(tags.contains("app-abc.js"), "{tags}");
        assert!(!tags.contains("Welcome-ghi.js"), "{tags}");
    }

    #[test]
    fn the_hot_tags_point_at_the_vite_dev_server() {
        let tags = hot_tags("http://localhost:5173").expect("a dev origin");
        assert!(tags.contains("http://localhost:5173/build/@vite/client"), "{tags}");
        assert!(tags.contains("http://localhost:5173/build/@react-refresh"), "{tags}");
        assert!(
            tags.contains("http://localhost:5173/build/resources/js/app.tsx"),
            "{tags}"
        );
        assert!(hot_tags("localhost:5173").is_none());
        assert!(hot_tags("http://localhost:5173/\"><script>").is_none());
    }

    #[test]
    fn asset_paths_cannot_climb_out_of_the_build() {
        assert_eq!(safe_asset_path("assets/app.js").as_deref(), Some("assets/app.js"));
        assert!(safe_asset_path("../.env").is_none());
        assert!(safe_asset_path("assets/../../.env").is_none());
        assert!(safe_asset_path("/etc/passwd").is_none());
        assert!(safe_asset_path("").is_none());
        assert!(resolve_inside(Path::new("public/build"), "../favicon.ico").is_none());
    }

    #[test]
    fn content_types_follow_the_extension() {
        assert_eq!(
            content_type(Path::new("assets/app.js")),
            "text/javascript; charset=utf-8"
        );
        assert_eq!(content_type(Path::new("assets/app.css")), "text/css; charset=utf-8");
        assert_eq!(
            content_type(Path::new(".vite/manifest.json")),
            "application/json; charset=utf-8"
        );
        assert_eq!(content_type(Path::new("assets/font.woff2")), "font/woff2");
    }
}
