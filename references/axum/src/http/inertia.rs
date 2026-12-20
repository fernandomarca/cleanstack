//! The Inertia protocol adapter (ADR 0008 phase 3), written here rather than
//! taken from a young crate, as the ADR decides: a first visit answers HTML
//! carrying the page object, a visit with the `X-Inertia` header answers the
//! page object as JSON (`X-Inertia: true`, `Vary: X-Inertia`), a `GET` whose
//! `X-Inertia-Version` no longer matches the asset version answers `409` with
//! `X-Inertia-Location` so the browser makes a full visit and reloads the
//! assets, partial reloads honour `only`/`except`, and a web mutation
//! redirects `303` so the client follows it with a `GET`. The shared props
//! are the Laravel for Rust reference's (`auth.user`, `name`, `status`); the
//! HTML shell is minimal until the frontend build lands, when it will carry
//! the built assets beside the page object.

use std::path::PathBuf;

use axum::Json;
use axum::extract::{FromRequestParts, Request};
use axum::http::header::{CONTENT_TYPE, LOCATION, VARY};
use axum::http::request::Parts;
use axum::http::{HeaderMap, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{Html, IntoResponse, Response};
use infrastructure::identity::UserModel;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::AppState;

/// The headers the Inertia client speaks, as `@inertiajs/react` sends them.
const INERTIA_HEADER: &str = "x-inertia";
const VERSION_HEADER: &str = "x-inertia-version";
const LOCATION_HEADER: &str = "x-inertia-location";
const PARTIAL_COMPONENT_HEADER: &str = "x-inertia-partial-component";
const PARTIAL_DATA_HEADER: &str = "x-inertia-partial-data";
const PARTIAL_EXCEPT_HEADER: &str = "x-inertia-partial-except";

/// One visit, as the adapter sees it: whether the Inertia client made it,
/// where it went, and the partial-reload headers it carried. Handlers take
/// one beside their other extractors and hand it the page to render.
pub struct Inertia {
    is_inertia: bool,
    url: String,
    partial_component: Option<String>,
    partial_data: Option<String>,
    partial_except: Option<String>,
}

impl FromRequestParts<AppState> for Inertia {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &AppState) -> Result<Self, Self::Rejection> {
        Ok(Self::from_headers(parts.uri.to_string(), parts.headers.clone()))
    }
}

impl Inertia {
    fn from_headers(url: String, headers: HeaderMap) -> Self {
        let header = |name: &str| {
            headers
                .get(name)
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned)
        };
        Self {
            is_inertia: header(INERTIA_HEADER).is_some_and(|value| value.eq_ignore_ascii_case("true")),
            url,
            partial_component: header(PARTIAL_COMPONENT_HEADER),
            partial_data: header(PARTIAL_DATA_HEADER),
            partial_except: header(PARTIAL_EXCEPT_HEADER),
        }
    }

    /// Whether the Inertia client made this visit, rather than a browser
    /// arriving for the first time.
    pub fn is_inertia(&self) -> bool {
        self.is_inertia
    }

    /// Renders `component` with `props`: the page object as JSON for an
    /// Inertia visit, embedded in the HTML shell for a first visit. The
    /// shared props ride along either way, and a partial reload of this
    /// component narrows the props to the ones it asked for.
    pub fn render(
        &self,
        state: &AppState,
        user: Option<&UserModel>,
        component: &str,
        props: Map<String, Value>,
    ) -> Response {
        let mut all = shared_props(state, user);
        all.extend(props);
        let props = self.partial_props(component, all);

        let page = json!({
            "component": component,
            "props": props,
            "url": self.url,
            "version": asset_version(),
            "clearHistory": false,
            "encryptHistory": false,
        });

        if self.is_inertia {
            ([(INERTIA_HEADER, "true"), (VARY.as_str(), "X-Inertia")], Json(page)).into_response()
        } else {
            (
                [
                    (CONTENT_TYPE.as_str(), "text/html; charset=utf-8"),
                    (VARY.as_str(), "X-Inertia"),
                ],
                Html(shell(&state.config.name, &page)),
            )
                .into_response()
        }
    }

    /// The props a partial reload asked for: `only` keeps just the named
    /// ones, `except` drops them, and a reload naming another component is
    /// a full visit of this page. Shared props are not exempt — the client
    /// asks for them by name when it wants them.
    fn partial_props(&self, component: &str, props: Map<String, Value>) -> Map<String, Value> {
        if !self.is_inertia || self.partial_component.as_deref() != Some(component) {
            return props;
        }
        let mut props = props;
        if let Some(only) = &self.partial_data {
            let only: Vec<&str> = split_props(only);
            props.retain(|key, _| only.contains(&key.as_str()));
        }
        if let Some(except) = &self.partial_except {
            for key in split_props(except) {
                props.remove(key);
            }
        }
        props
    }
}

/// The shared props every page carries, identical to the reference's
/// `handle_inertia_requests.rs`: the signed-in user (id, name, email,
/// is_admin — nothing else of the record), the application name, and the
/// flash status, which stays empty until a handler flashes one.
fn shared_props(state: &AppState, user: Option<&UserModel>) -> Map<String, Value> {
    let user = user.map(|user| {
        json!({
            "id": user.id.to_string(),
            "name": user.name,
            "email": user.email,
            "is_admin": user.is_admin(),
        })
    });
    let mut props = Map::new();
    props.insert("auth".to_owned(), json!({ "user": user }));
    props.insert("name".to_owned(), json!(state.config.name));
    props.insert("status".to_owned(), Value::Null);
    props
}

fn split_props(list: &str) -> Vec<&str> {
    list.split(',').map(str::trim).filter(|name| !name.is_empty()).collect()
}

/// The minimal HTML shell a first visit answers with: the page object in
/// the JSON script element Inertia v3 reads, and the element the client
/// mounts into. The built assets join it when the frontend lands.
fn shell(app_name: &str, page: &Value) -> String {
    // A `</script>` inside a prop value must not close the element early.
    let page = page.to_string().replace("</", "<\\/");
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>{}</title>\n</head>\n<body>\n\
         <script data-page=\"app\" type=\"application/json\">{page}</script>\n\
         <div id=\"app\"></div>\n</body>\n</html>\n",
        escape_html(app_name),
    )
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The redirect a web mutation answers with: `303`, so the Inertia client
/// (and any browser) follows it with a `GET` whatever the mutation's method
/// was, never replaying the mutation at the target.
pub fn redirect_after_mutation(location: &str) -> Response {
    (StatusCode::SEE_OTHER, [(LOCATION.as_str(), location)]).into_response()
}

/// The asset version the client compares its own against: the hash of the
/// Vite manifest when a frontend build exists, so a deploy that changes
/// the assets changes the version and stale clients reload; without a
/// build, a stable version derived from this package, so visits agree
/// with each other until the build arrives.
pub fn asset_version() -> String {
    for manifest in manifest_paths() {
        if let Ok(bytes) = std::fs::read(&manifest) {
            return hex::encode(Sha256::digest(&bytes));
        }
    }
    hex::encode(Sha256::digest(format!(
        "{}:{}",
        env!("CARGO_PKG_NAME"),
        env!("CARGO_PKG_VERSION")
    )))
}

/// Where a Vite build leaves its manifest, beside the working directory
/// the server runs from and beside this crate for the test suites.
fn manifest_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for root in [PathBuf::from("."), PathBuf::from(env!("CARGO_MANIFEST_DIR"))] {
        paths.push(root.join("public/build/.vite/manifest.json"));
        paths.push(root.join("public/build/manifest.json"));
    }
    paths
}

/// The version check on the web routes: an Inertia `GET` carrying a stale
/// `X-Inertia-Version` is answered `409` with `X-Inertia-Location` naming
/// the visited URL, so the client makes a full visit there and picks up
/// the new assets. Mutations are never refused this way — a form already
/// open still submits — and a first visit has no version to compare.
pub async fn version_check(request: Request, next: Next) -> Response {
    let stale = request.method() == Method::GET
        && request
            .headers()
            .get(INERTIA_HEADER)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.eq_ignore_ascii_case("true"))
        && request
            .headers()
            .get(VERSION_HEADER)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|version| version != asset_version());
    if stale {
        let location = request.uri().to_string();
        return (
            StatusCode::CONFLICT,
            [(LOCATION_HEADER, location.as_str()), (VARY.as_str(), "X-Inertia")],
        )
            .into_response();
    }
    next.run(request).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inertia_visit(headers: &[(&str, &str)]) -> Inertia {
        let mut map = HeaderMap::new();
        for (name, value) in headers {
            map.insert(
                axum::http::HeaderName::from_bytes(name.as_bytes()).unwrap(),
                value.parse().unwrap(),
            );
        }
        Inertia::from_headers("/users".to_owned(), map)
    }

    fn props() -> Map<String, Value> {
        let mut props = Map::new();
        props.insert("users".to_owned(), json!([]));
        props.insert("filters".to_owned(), json!({}));
        props.insert("auth".to_owned(), json!({ "user": null }));
        props
    }

    #[test]
    fn a_partial_reload_keeps_only_the_requested_props() {
        let visit = inertia_visit(&[
            ("x-inertia", "true"),
            ("x-inertia-partial-component", "Users/Index"),
            ("x-inertia-partial-data", "users, filters"),
        ]);
        let kept = visit.partial_props("Users/Index", props());
        assert!(kept.contains_key("users") && kept.contains_key("filters"));
        assert!(!kept.contains_key("auth"), "shared props stay home unasked");
    }

    #[test]
    fn a_partial_reload_drops_the_excepted_props() {
        let visit = inertia_visit(&[
            ("x-inertia", "true"),
            ("x-inertia-partial-component", "Users/Index"),
            ("x-inertia-partial-except", "users"),
        ]);
        let kept = visit.partial_props("Users/Index", props());
        assert!(!kept.contains_key("users"));
        assert!(kept.contains_key("auth") && kept.contains_key("filters"));
    }

    #[test]
    fn a_partial_reload_of_another_component_is_a_full_visit() {
        let visit = inertia_visit(&[
            ("x-inertia", "true"),
            ("x-inertia-partial-component", "Welcome"),
            ("x-inertia-partial-data", "users"),
        ]);
        assert_eq!(visit.partial_props("Users/Index", props()).len(), 3);
    }

    #[test]
    fn the_asset_version_is_stable_and_not_empty() {
        assert!(!asset_version().is_empty());
        assert_eq!(asset_version(), asset_version());
    }

    #[test]
    fn the_shell_carries_the_page_object_without_closing_early() {
        let page = json!({ "component": "Welcome", "props": { "x": "</script>" } });
        let html = shell("Axum <Clean>", &page);
        assert!(html.contains("data-page=\"app\""), "{html}");
        assert!(html.contains("Welcome"), "{html}");
        assert!(
            !html.contains("\"</script>\""),
            "the prop cannot close the element: {html}"
        );
        assert!(html.contains("Axum &lt;Clean&gt;"), "{html}");
    }
}
