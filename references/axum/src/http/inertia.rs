//! The Inertia protocol adapter (ADR 0008 phase 3), written here rather than
//! taken from a young crate, as the ADR decides: a first visit answers HTML
//! carrying the page object, a visit with the `X-Inertia` header answers the
//! page object as JSON (`X-Inertia: true`, `Vary: X-Inertia`), a `GET` whose
//! `X-Inertia-Version` no longer matches the asset version answers `409` with
//! `X-Inertia-Location` so the browser makes a full visit and reloads the
//! assets, partial reloads honour `only`/`except`, and a web mutation
//! redirects `303` so the client follows it with a `GET`. The shared props
//! are the Laravel for Rust reference's (`auth.user`, `name`, `status`) plus
//! `broadcasting.enabled` for the realtime client, the
//! `errors` prop and the page's `flash` carry what the previous request
//! flashed into the session — each consumed by the page that shows it, once
//! — and a web failure renders the reference's `Error` page under its real
//! status, while a web validation failure redirects back with the `errors`
//! prop instead of the `/api`'s `422`. The HTML shell carries the frontend
//! beside the page object: the built assets from `public/build` in
//! production, the Vite dev server's entry while `public/hot` exists, and
//! nothing but the page object when neither does (see `http::assets`).

use axum::Json;
use axum::body::Body;
use axum::extract::{FromRequestParts, Request, State};
use axum::http::header::{CONTENT_TYPE, LOCATION, REFERER, SET_COOKIE, VARY};
use axum::http::request::Parts;
use axum::http::{HeaderMap, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{Html, IntoResponse, Response};
use infrastructure::identity::UserModel;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use tower_sessions::Session;

use crate::AppState;
use crate::http::actor::session_user;
use crate::http::assets;
use crate::http::errors::HttpError;

/// The headers the Inertia client speaks, as `@inertiajs/react` sends them.
const INERTIA_HEADER: &str = "x-inertia";
const VERSION_HEADER: &str = "x-inertia-version";
const LOCATION_HEADER: &str = "x-inertia-location";
const PARTIAL_COMPONENT_HEADER: &str = "x-inertia-partial-component";
const PARTIAL_DATA_HEADER: &str = "x-inertia-partial-data";
const PARTIAL_EXCEPT_HEADER: &str = "x-inertia-partial-except";

/// The session key a flashed status message is shared from, as the
/// reference's `handle_inertia_requests.rs` reads it (`->with('status', …)`
/// in Laravel terms): the next page carries it as the `status` prop, once.
pub const STATUS_KEY: &str = "status";

/// The session key the validation errors a redirect back flashed are shared
/// from: the next page carries them as the `errors` prop, once.
const ERRORS_KEY: &str = "errors";

/// The session key the flash data (`inertia::flash` in the reference) is
/// kept under: the next page carries it as the page object's `flash`, once.
const FLASH_KEY: &str = "flash";

/// One visit, as the adapter sees it: whether the Inertia client made it,
/// where it went, the partial-reload headers it carried, and the session
/// its flashed data lives in. Handlers take one beside their other
/// extractors and hand it the page to render.
#[derive(Clone)]
pub struct Inertia {
    is_inertia: bool,
    method: Method,
    url: String,
    referer: Option<String>,
    partial_component: Option<String>,
    partial_data: Option<String>,
    partial_except: Option<String>,
    session: Option<Session>,
}

impl<S> FromRequestParts<S> for Inertia
where
    S: Send + Sync,
{
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Ok(Self::from_parts(
            parts.method.clone(),
            parts.uri.to_string(),
            &parts.headers,
            parts.extensions.get::<Session>().cloned(),
        ))
    }
}

impl Inertia {
    fn from_parts(method: Method, url: String, headers: &HeaderMap, session: Option<Session>) -> Self {
        let header = |name: &str| {
            headers
                .get(name)
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned)
        };
        Self {
            is_inertia: header(INERTIA_HEADER).is_some_and(|value| value.eq_ignore_ascii_case("true")),
            method,
            url,
            referer: header(REFERER.as_str()),
            partial_component: header(PARTIAL_COMPONENT_HEADER),
            partial_data: header(PARTIAL_DATA_HEADER),
            partial_except: header(PARTIAL_EXCEPT_HEADER),
            session,
        }
    }

    /// The visit a middleware is looking at, from the request it wraps.
    fn from_request(request: &Request) -> Self {
        Self::from_parts(
            request.method().clone(),
            request.uri().to_string(),
            request.headers(),
            request.extensions().get::<Session>().cloned(),
        )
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
    pub async fn render(
        &self,
        state: &AppState,
        user: Option<&UserModel>,
        component: &str,
        props: Map<String, Value>,
    ) -> Result<Response, HttpError> {
        self.render_with_status(state, user, StatusCode::OK, component, props)
            .await
    }

    /// The reference's `Error` page for a web failure, under the failure's
    /// real status: the component the shared `Error.tsx` renders, with its
    /// `error` prop, as JSON for an Inertia visit and HTML for a first one.
    /// Rendering it never fails the request a second time: if the session
    /// cannot be read for the flashed data, the page renders without it.
    pub async fn render_error(
        &self,
        state: &AppState,
        user: Option<&UserModel>,
        status: StatusCode,
        message: &str,
    ) -> Response {
        let mut props = Map::new();
        props.insert(
            "error".to_owned(),
            json!({ "status": status.as_u16(), "message": message }),
        );
        match self
            .render_with_status(state, user, status, "Error", props.clone())
            .await
        {
            Ok(response) => response,
            Err(_) => {
                let detached = Self {
                    session: None,
                    ..self.clone()
                };
                detached
                    .render_with_status(state, user, status, "Error", props)
                    .await
                    .unwrap_or_else(|error| error.into_response())
            }
        }
    }

    async fn render_with_status(
        &self,
        state: &AppState,
        user: Option<&UserModel>,
        status: StatusCode,
        component: &str,
        props: Map<String, Value>,
    ) -> Result<Response, HttpError> {
        // What the previous request flashed is shown by this page and then
        // gone — unless a partial reload of this component leaves the prop
        // home, in which case it stays flashed for the page that asks.
        let flashed_status = if self.will_include(component, "status") {
            self.take::<String>(STATUS_KEY).await?
        } else {
            None
        };
        let errors = if self.will_include(component, "errors") {
            self.take::<Map<String, Value>>(ERRORS_KEY).await?
        } else {
            None
        };
        let flash = self.take::<Map<String, Value>>(FLASH_KEY).await?;

        let mut all = shared_props(state, user, flashed_status, errors);
        all.extend(props);
        let props = self.partial_props(component, all);

        let page = json!({
            "component": component,
            "props": props,
            "url": self.url,
            "version": asset_version(),
            "flash": flash.unwrap_or_default(),
            "clearHistory": false,
            "encryptHistory": false,
        });

        Ok(if self.is_inertia {
            (
                status,
                [(INERTIA_HEADER, "true"), (VARY.as_str(), "X-Inertia")],
                Json(page),
            )
                .into_response()
        } else {
            (
                status,
                [
                    (CONTENT_TYPE.as_str(), "text/html; charset=utf-8"),
                    (VARY.as_str(), "X-Inertia"),
                ],
                Html(shell(&state.config.name, component, &page)),
            )
                .into_response()
        })
    }

    /// Takes a flashed value out of the session, so the page that shows it
    /// is the only one that does. A key that was never flashed leaves the
    /// session untouched — removing an absent key would still mark it
    /// modified and set its cookie on every page.
    async fn take<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>, HttpError> {
        let Some(session) = &self.session else {
            return Ok(None);
        };
        match session.get::<T>(key).await.map_err(HttpError::internal)? {
            Some(value) => {
                session.remove::<T>(key).await.map_err(HttpError::internal)?;
                Ok(Some(value))
            }
            None => Ok(None),
        }
    }

    /// Whether `prop` will be in the page this visit renders, once a
    /// partial reload of `component` has narrowed the props: a reload
    /// naming another component is a full visit and carries everything.
    fn will_include(&self, component: &str, prop: &str) -> bool {
        if !self.is_inertia || self.partial_component.as_deref() != Some(component) {
            return true;
        }
        if let Some(only) = &self.partial_data
            && !split_props(only).contains(&prop)
        {
            return false;
        }
        if let Some(except) = &self.partial_except
            && split_props(except).contains(&prop)
        {
            return false;
        }
        true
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

    /// Where a redirect back goes: the page the form was on, from the
    /// referer the browser sent (its path alone — a referer naming another
    /// host still only ever sends the browser to a path here), or the form
    /// the route belongs to when no referer arrived, by the method and the
    /// path's shape alone, whatever the resource: a store (`POST /{r}`)
    /// goes back to its create form, an update (`PUT`/`PATCH /{r}/{id}`) to
    /// its edit form, and anything else — the login form, a visit — to
    /// itself.
    fn redirect_back_location(&self, path: &str) -> String {
        if let Some(location) = self.referer.as_deref().and_then(referer_path) {
            return location;
        }
        if path == "/login" || matches!(self.method, Method::GET | Method::HEAD) {
            return path.to_owned();
        }
        let segments: Vec<&str> = path
            .strip_prefix('/')
            .map(|rest| rest.split('/').collect())
            .unwrap_or_default();
        let resource_path = !segments.is_empty() && segments.iter().all(|segment| !segment.is_empty());
        if resource_path && self.method == Method::POST && segments.len() == 1 {
            format!("{path}/create")
        } else if resource_path && matches!(self.method, Method::PUT | Method::PATCH) && segments.len() == 2 {
            format!("{path}/edit")
        } else {
            path.to_owned()
        }
    }
}

/// The shared props every page carries, identical to the reference's
/// `handle_inertia_requests.rs`: the signed-in user (id, name, email,
/// is_admin — nothing else of the record), the application name, and the
/// flash status — beside the `errors` prop every Inertia page carries, the
/// validation messages the previous request flashed, or none, and the one
/// divergence realtime needs (ADR 0008): `broadcasting.enabled`, read from
/// the broadcaster the edge actually installed rather than the
/// configuration, so a page connects its realtime client only while
/// broadcasting is on — with Redis unreachable at startup the edge falls
/// back to the log broadcaster (see `AppState::connect`) and the prop says
/// so instead of promising a socket that would answer `503`.
fn shared_props(
    state: &AppState,
    user: Option<&UserModel>,
    status: Option<String>,
    errors: Option<Map<String, Value>>,
) -> Map<String, Value> {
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
    props.insert("status".to_owned(), json!(status));
    props.insert("errors".to_owned(), Value::Object(errors.unwrap_or_default()));
    props.insert(
        "broadcasting".to_owned(),
        json!({ "enabled": state.broadcaster.enabled() }),
    );
    props
}

fn split_props(list: &str) -> Vec<&str> {
    list.split(',').map(str::trim).filter(|name| !name.is_empty()).collect()
}

/// The path (and query) a referer names, whether it arrived absolute, as a
/// browser sends it, or as the path alone. Anything else — a scheme-relative
/// `//host`, a bare word — names no page here, and neither does a path a
/// browser would read as scheme-relative once it normalises it: `//host`,
/// `/\host` and `/<TAB>/host` (the tab stripped in URL parsing) all leave
/// this origin, whichever branch of the referer they arrived in, so the
/// character after the leading slash may not be `/`, `\` or a control.
fn referer_path(referer: &str) -> Option<String> {
    let path = if referer.starts_with('/') {
        referer
    } else {
        let (_, after_scheme) = referer.split_once("://")?;
        let slash = after_scheme.find('/')?;
        &after_scheme[slash..]
    };
    let mut chars = path.chars();
    let local = chars.next() == Some('/')
        && chars
            .next()
            .is_none_or(|second| second != '/' && second != '\\' && !second.is_control());
    local.then(|| path.to_owned())
}

/// Flashes `value` under `key` for the next page, as the reference's
/// `inertia::flash("toast", …)` does: the page object after the redirect
/// carries it in its `flash`, and the page after that does not.
pub async fn flash(session: &Session, key: &str, value: impl Serialize) -> Result<(), HttpError> {
    let mut flashed = session
        .get::<Map<String, Value>>(FLASH_KEY)
        .await
        .map_err(HttpError::internal)?
        .unwrap_or_default();
    flashed.insert(
        key.to_owned(),
        serde_json::to_value(value).map_err(HttpError::internal)?,
    );
    session.insert(FLASH_KEY, flashed).await.map_err(HttpError::internal)
}

/// The HTML shell a first visit answers with: the page object in the JSON
/// script element Inertia v3 reads, the element the client mounts into, and
/// the frontend's tags (`http::assets`) — the built entry and styles, the
/// Vite dev server's entry in development, or none before the first build,
/// when the shell stays minimal. The fonts are the reference's
/// `resources/views/app.html` ones, beside its `antialiased` body.
fn shell(app_name: &str, component: &str, page: &Value) -> String {
    shell_with_tags(app_name, page, &assets::head_tags(component))
}

fn shell_with_tags(app_name: &str, page: &Value, tags: &str) -> String {
    // A prop value must not break out of the JSON script element: escaping
    // only `</` still lets `<!--<script>` open a comment-and-script state
    // the element's own close tag no longer ends where it should. Escape
    // `<`, `>` and `&` as JSON unicode escapes (PHP's JSON_HEX_TAG |
    // JSON_HEX_AMP, as Laravel's Inertia adapter serialises): they occur
    // only inside string literals of the serialised page, and the client's
    // JSON parser reads them back as the original characters.
    let page = page
        .to_string()
        .replace('&', "\\u0026")
        .replace('<', "\\u003c")
        .replace('>', "\\u003e");
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>{}</title>\n\
         <link rel=\"icon\" href=\"/favicon.ico\">\n\
         <link rel=\"preconnect\" href=\"https://fonts.bunny.net\">\n\
         <link rel=\"stylesheet\" href=\"https://fonts.bunny.net/css?family=instrument-sans:400,500,600|instrument-serif:400,400i\">\n\
         {tags}</head>\n<body class=\"antialiased\">\n\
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

/// How a web failure answers, where the `/api` keeps its JSON: a validation
/// failure (`422` from an extractor or a use case) redirects back to the
/// form with the messages flashed as the `errors` prop — one string per
/// field, as the shared pages read them — and a `403`, `404` or `500`
/// renders the `Error` page under its real status. Login is the exception
/// the session slice's contract keeps: without the Inertia header it keeps
/// answering its JSON `422`, and only an Inertia visit is redirected back
/// to the form. Everything else — the guest redirect, the CSRF `419`, the
/// version `409`, the `503`s — passes through as it was answered, and so
/// does every refusal of the realtime WebSocket (`/broadcasting/ws`): it is
/// not a page, and its `403` for a cross-origin handshake keeps the JSON
/// code the edge answered with, as its `401` and `503` already do.
pub async fn web_errors(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let inertia = Inertia::from_request(&request);
    let path = request.uri().path().to_owned();
    let response = next.run(request).await;
    let status = response.status();

    let validation = status == StatusCode::UNPROCESSABLE_ENTITY && (path != "/login" || inertia.is_inertia());
    let error_page = path != "/broadcasting/ws"
        && matches!(
            status,
            StatusCode::FORBIDDEN | StatusCode::NOT_FOUND | StatusCode::INTERNAL_SERVER_ERROR
        );
    if !validation && !error_page {
        return response;
    }

    let (parts, body) = response.into_parts();
    let bytes = axum::body::to_bytes(body, 1 << 20).await.unwrap_or_default();
    let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    let cookies: Vec<_> = parts.headers.get_all(SET_COOKIE).iter().cloned().collect();
    let mut answer = if validation {
        match redirect_back_with_errors(&inertia, &path, &body).await {
            Some(answer) => answer,
            // Nothing to flash, or nowhere to flash it: the answer stands.
            None => Response::from_parts(parts, Body::from(bytes)),
        }
    } else {
        let message = body["message"]
            .as_str()
            .unwrap_or_else(|| status.canonical_reason().unwrap_or("Error"));
        let user = match &inertia.session {
            Some(session) => session_user(&state, session).await.ok().flatten(),
            None => None,
        };
        inertia.render_error(&state, user.as_ref(), status, message).await
    };
    for cookie in cookies {
        answer.headers_mut().append(SET_COOKIE, cookie);
    }
    answer
}

/// The redirect back a web validation failure answers with: the first
/// message per field flashed as the `errors` prop, `303` after a mutation
/// so the form is re-read with a `GET` (`302` after a visit, as Laravel
/// redirects back). `None` when the body carries no field errors to flash
/// or the visit has no session to flash them into.
async fn redirect_back_with_errors(inertia: &Inertia, path: &str, body: &Value) -> Option<Response> {
    let session = inertia.session.as_ref()?;
    let fields = body["errors"].as_object()?;
    let mut errors = Map::new();
    for (field, messages) in fields {
        let message = match messages {
            Value::Array(messages) => messages.first().and_then(Value::as_str),
            Value::String(message) => Some(message.as_str()),
            _ => None,
        };
        if let Some(message) = message {
            errors.insert(field.clone(), Value::String(message.to_owned()));
        }
    }
    if errors.is_empty() {
        return None;
    }
    session.insert(ERRORS_KEY, errors).await.ok()?;

    let status = if matches!(inertia.method, Method::GET | Method::HEAD) {
        StatusCode::FOUND
    } else {
        StatusCode::SEE_OTHER
    };
    Some((status, [(LOCATION.as_str(), inertia.redirect_back_location(path))]).into_response())
}

/// The asset version the client compares its own against: the hash of the
/// Vite manifest when a frontend build exists, so a deploy that changes
/// the assets changes the version and stale clients reload; without a
/// build, a stable version derived from this package, so visits agree
/// with each other until the build arrives.
pub fn asset_version() -> String {
    if let Some(bytes) = assets::manifest_bytes() {
        return hex::encode(Sha256::digest(&bytes));
    }
    hex::encode(Sha256::digest(format!(
        "{}:{}",
        env!("CARGO_PKG_NAME"),
        env!("CARGO_PKG_VERSION")
    )))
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
        Inertia::from_parts(Method::GET, "/users".to_owned(), &map, None)
    }

    /// A visit with no referer, as a client that sent none makes it.
    fn visit_without_referer(method: Method) -> Inertia {
        Inertia::from_parts(method, "/products".to_owned(), &HeaderMap::new(), None)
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
    fn a_flashed_prop_a_partial_reload_leaves_home_is_not_consumed() {
        let visit = inertia_visit(&[
            ("x-inertia", "true"),
            ("x-inertia-partial-component", "Users/Index"),
            ("x-inertia-partial-data", "users"),
        ]);
        assert!(!visit.will_include("Users/Index", "errors"));
        assert!(
            visit.will_include("Users/Create", "errors"),
            "another page is a full visit"
        );
    }

    #[test]
    fn a_redirect_back_goes_to_the_referers_path() {
        let visit = inertia_visit(&[("referer", "https://example.test/users/create?from=nav")]);
        assert_eq!(visit.redirect_back_location("/users"), "/users/create?from=nav");

        let visit = inertia_visit(&[("referer", "//elsewhere.test/users/create")]);
        assert_eq!(
            visit.redirect_back_location("/login"),
            "/login",
            "a scheme-relative referer names no page here"
        );
    }

    #[test]
    fn a_referer_a_browser_would_read_as_another_host_names_no_page_here() {
        // The three spellings of a scheme-relative URL a browser
        // normalises to `//evil.test/…`, as the path alone and inside an
        // absolute referer alike: none may reach the `Location`.
        for referer in [
            "//evil.test/phish",
            "/\\evil.test/phish",
            "/\t/evil.test/phish",
            "https://example.test//evil.test/phish",
            "https://example.test/\\evil.test/phish",
            "https://example.test/\t/evil.test/phish",
        ] {
            assert_eq!(referer_path(referer), None, "{referer:?}");
        }
        // The local paths either branch legitimately carries still pass.
        assert_eq!(referer_path("/").as_deref(), Some("/"));
        assert_eq!(referer_path("/users/create").as_deref(), Some("/users/create"));
        assert_eq!(
            referer_path("https://example.test/users/create").as_deref(),
            Some("/users/create")
        );
    }

    #[test]
    fn a_redirect_back_without_a_referer_goes_to_the_form() {
        let visit = inertia_visit(&[]);
        assert_eq!(visit.redirect_back_location("/login"), "/login");
        assert_eq!(
            visit.redirect_back_location("/users"),
            "/users",
            "a visit re-reads itself"
        );
    }

    #[test]
    fn a_redirect_back_without_a_referer_finds_any_resources_form() {
        // Not just the reference's own users: the form follows from the
        // method and the path's shape, whatever the resource is called.
        let store = visit_without_referer(Method::POST);
        assert_eq!(store.redirect_back_location("/products"), "/products/create");
        assert_eq!(
            store.redirect_back_location("/login"),
            "/login",
            "the login form is its own page"
        );
        assert_eq!(
            store.redirect_back_location("/products/42"),
            "/products/42",
            "a store is one segment"
        );

        for method in [Method::PUT, Method::PATCH] {
            let update = visit_without_referer(method);
            assert_eq!(update.redirect_back_location("/products/42"), "/products/42/edit");
            assert_eq!(
                update.redirect_back_location("/products"),
                "/products",
                "an update names the record"
            );
            assert_eq!(
                update.redirect_back_location("/products/42/edit"),
                "/products/42/edit",
                "deeper than the record is no update"
            );
        }

        let visit = visit_without_referer(Method::GET);
        assert_eq!(visit.redirect_back_location("/products"), "/products");
        assert_eq!(visit.redirect_back_location("/products/42"), "/products/42");

        let destroy = visit_without_referer(Method::DELETE);
        assert_eq!(
            destroy.redirect_back_location("/products/42"),
            "/products/42",
            "only a store or an update has a form to go back to"
        );
    }

    #[test]
    fn the_asset_version_is_stable_and_not_empty() {
        assert!(!asset_version().is_empty());
        assert_eq!(asset_version(), asset_version());
    }

    #[test]
    fn the_shell_carries_the_page_object_without_closing_early() {
        let page = json!({ "component": "Welcome", "props": { "x": "</script>" } });
        let html = shell_with_tags(
            "Axum <Clean>",
            &page,
            "<script type=\"module\" src=\"/build/assets/app.js\"></script>\n",
        );
        assert!(html.contains("data-page=\"app\""), "{html}");
        assert!(html.contains("Welcome"), "{html}");
        assert!(
            !html.contains("\"</script>\""),
            "the prop cannot close the element: {html}"
        );
        assert!(html.contains("Axum &lt;Clean&gt;"), "{html}");
        assert!(
            html.contains("/build/assets/app.js"),
            "the built entry rides along: {html}"
        );
        let minimal = shell_with_tags("Axum", &page, "");
        assert!(!minimal.contains("/build/"), "no build, no asset tags: {minimal}");
    }

    #[test]
    fn the_shell_escapes_html_metacharacters_in_props() {
        // `<!--<script>` survived the old `</`-only escape and broke the
        // shell; `<`, `>` and `&` now serialise as JSON unicode escapes,
        // which the client's parser reads back unchanged.
        let page = json!({
            "component": "Welcome",
            "props": { "x": "<!--<script>alert(1)</script>", "y": "a & b > c" },
        });
        let html = shell_with_tags("Axum", &page, "");
        assert!(!html.contains("<!--"), "no comment opens in the shell: {html}");
        assert!(
            html.contains("\\u003c!--\\u003cscript\\u003ealert(1)\\u003c/script\\u003e"),
            "the prop is escaped, not dropped: {html}"
        );
        assert!(html.contains("a \\u0026 b \\u003e c"), "{html}");
        let embedded = html
            .split("type=\"application/json\">")
            .nth(1)
            .and_then(|rest| rest.split("</script>").next())
            .expect("the page object element");
        let parsed: Value = serde_json::from_str(embedded).expect("the embedded page parses");
        assert_eq!(parsed, page, "the escapes round-trip through JSON");
    }
}
