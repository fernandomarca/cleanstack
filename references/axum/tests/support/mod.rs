//! A scratch database per test, built by the migrations, for the suites that run against
//! PostgreSQL, plus the in-process HTTP client the feature suites drive the edge with.
//! The database suites are gated on `TEST_DATABASE_URL`: point it at a database the test
//! user may create and drop databases beside (the `postgres` database of a local
//! cluster, say), such as `postgres://postgres@localhost/postgres`. Without it each test
//! prints why it is skipping and passes, so `cargo test` stays green on a machine with
//! no PostgreSQL; with it, the suites run for real. Never point it at a database with
//! data you care about: the scratch databases it creates are dropped again, but it
//! connects with whatever rights the URL carries.

// Each suite uses the part of this support it needs.
#![allow(dead_code)]

use std::env;
use std::net::SocketAddr;

use app::config::Config;
use app::{AppState, router};
use application::identity::ports::PasswordHasher;
use axum::Router;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use infrastructure::identity::Argon2PasswordHasher;
use infrastructure::shared::Database;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tower::ServiceExt;
use uuid::Uuid;

pub struct TestDb {
    pub db: Database,
    /// The scratch database's own URL, for console commands configured by URL.
    pub url: String,
    admin: Database,
    name: String,
}

/// `None` when `TEST_DATABASE_URL` is unset: the caller skips, saying so.
pub async fn test_db() -> Option<TestDb> {
    let url = env::var("TEST_DATABASE_URL").ok()?;
    let name = format!("cleanstack_test_{}", Uuid::now_v7().simple());

    let admin = Database::connect(&url).await.expect("TEST_DATABASE_URL connects");
    admin
        .execute_unprepared(&format!("CREATE DATABASE \"{name}\""))
        .await
        .expect("the test user can create a scratch database");

    let url = with_database(&url, &name);
    let db = Database::connect(&url).await.expect("the scratch database connects");
    migration::migrate(&db)
        .await
        .expect("the migrations build the scratch database");

    Some(TestDb { db, url, admin, name })
}

/// The same URL pointing at another database: the last path segment is the database name.
fn with_database(url: &str, name: &str) -> String {
    let (base, query) = match url.split_once('?') {
        Some((base, query)) => (base, format!("?{query}")),
        None => (url, String::new()),
    };
    let base = match base.rsplit_once('/') {
        Some((head, _)) => head,
        None => base,
    };
    format!("{base}/{name}{query}")
}

impl TestDb {
    /// Drops the scratch database. Call it at the end of the test; a panicking test leaves
    /// its uniquely named database behind for inspection instead.
    pub async fn cleanup(self) {
        drop(self.db);
        self.admin
            .execute_unprepared(&format!("DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)", self.name))
            .await
            .expect("the scratch database drops");
    }

    /// The application over this scratch database, in the `testing` environment (no docs).
    pub fn app(&self) -> TestApp {
        self.app_with_queue(None)
    }

    /// The application dispatching to `queue`, so a test can assert on the jobs a
    /// request queued (a memory queue) or run them itself.
    pub fn app_with_queue(&self, queue: Option<infrastructure::queue::Queue>) -> TestApp {
        let config = self.config();
        let state = AppState::new(config, Some(self.db.clone()));
        let state = match queue {
            Some(queue) => state.with_queue(queue),
            None => state,
        };
        TestApp { router: router(state) }
    }

    // cleanstack:web:start
    /// The application over this scratch database with sessions stored in the Redis
    /// at `redis_url`, in the `testing` environment.
    pub fn session_app(&self, redis_url: &str) -> TestApp {
        self.session_app_in_env(redis_url, "testing")
    }

    /// `session_app` in another environment, for the rules that follow `APP_ENV`
    /// (what a missing `APP_KEY` means outside local development, say).
    pub fn session_app_in_env(&self, redis_url: &str, env: &str) -> TestApp {
        let mut config = self.config();
        config.env = env.to_owned();
        config.redis_url = redis_url.to_owned();
        TestApp {
            router: router(AppState::new(config, Some(self.db.clone()))),
        }
    }

    /// `session_app_in_env` with an `APP_KEY` configured, for the environments
    /// where sessions refuse to run without one (and mark their cookies
    /// `Secure`).
    pub fn session_app_in_env_with_key(&self, redis_url: &str, env: &str, app_key: &str) -> TestApp {
        let mut config = self.config();
        config.env = env.to_owned();
        config.redis_url = redis_url.to_owned();
        config.app_key = Some(app_key.to_owned());
        TestApp {
            router: router(AppState::new(config, Some(self.db.clone()))),
        }
    }

    // cleanstack:web:end

    /// A console configuration pointing at this scratch database, queueing in memory.
    pub fn config(&self) -> Config {
        Config {
            env: "testing".to_owned(),
            database_url: Some(self.url.clone()),
            queue_connection: "memory".to_owned(),
            ..Config::default()
        }
    }
}

/// The skip every gated test starts with, so the reason is printed, never silent.
#[macro_export]
macro_rules! test_db_or_skip {
    () => {
        match $crate::support::test_db().await {
            Some(test) => test,
            None => {
                eprintln!(
                    "skipping {}: set TEST_DATABASE_URL to a PostgreSQL the test user may \
                     create databases on, and this test runs against the SeaORM adapters",
                    module_path!()
                );
                return;
            }
        }
    };
}

/// The Redis the queue suites run against, from `TEST_REDIS_URL`, or `None` when it
/// is unset: the same printed-skip gate as `TEST_DATABASE_URL`.
pub fn test_redis_url() -> Option<String> {
    env::var("TEST_REDIS_URL").ok().filter(|url| !url.trim().is_empty())
}

/// The skip every Redis-gated test starts with, so the reason is printed, never silent.
#[macro_export]
macro_rules! test_redis_or_skip {
    () => {
        match $crate::support::test_redis_url() {
            Some(url) => url,
            None => {
                eprintln!(
                    "skipping {}: set TEST_REDIS_URL to a Redis the tests may use, \
                     and this test runs against Redis for real",
                    module_path!()
                );
                return;
            }
        }
    };
}

/// The password every seeded user signs in with, unless a test says otherwise.
pub const PASSWORD: &str = "test-password";

/// A seeded user: its id and a working bearer token for it.
pub struct SeededUser {
    pub id: Uuid,
    pub token: String,
}

/// Inserts a user straight into the table, with a known password and token, the way a
/// factory would: feature tests start from stored users, not from the API under test.
pub async fn seed_user(db: &Database, name: &str, email: &str, role: &str) -> SeededUser {
    let hash = Argon2PasswordHasher.hash(PASSWORD).await.unwrap();
    seed_user_with_hash(db, name, email, role, hash.as_str()).await
}

/// `seed_user` with a password hash the caller already computed, for seeding many users.
pub async fn seed_user_with_hash(db: &Database, name: &str, email: &str, role: &str, hash: &str) -> SeededUser {
    let id = Uuid::now_v7();
    let token = format!("test-token-{email}");
    let token_hash = hex::encode(Sha256::digest(&token));
    db.execute_unprepared(&format!(
        "INSERT INTO users (id, name, email, password, role, api_token, version, created_at, updated_at) \
         VALUES ('{id}', '{name}', '{email}', '{hash}', '{role}', '{token_hash}', 1, now(), now())"
    ))
    .await
    .expect("the user seeds");
    SeededUser { id, token }
}

/// An argon2 hash of `PASSWORD`, computed once for a batch of seeded users.
pub async fn password_hash() -> String {
    Argon2PasswordHasher.hash(PASSWORD).await.unwrap().as_str().to_owned()
}

/// The application under test, driven in process.
#[derive(Clone)]
pub struct TestApp {
    router: Router,
}

impl TestApp {
    /// An application with no database configured, in the given environment.
    pub fn without_database(env: &str) -> Self {
        let config = Config {
            env: env.to_owned(),
            ..Config::default()
        };
        Self {
            router: router(AppState::new(config, None)),
        }
    }

    pub async fn get(&self, path: &str) -> TestResponse {
        self.request(Method::GET, path, None, None, &[]).await
    }

    pub async fn get_as(&self, path: &str, token: &str) -> TestResponse {
        self.request(Method::GET, path, Some(token), None, &[]).await
    }

    pub async fn post(&self, path: &str, token: Option<&str>, body: Value) -> TestResponse {
        self.request(Method::POST, path, token, Some(body), &[]).await
    }

    pub async fn put(&self, path: &str, token: Option<&str>, body: Value) -> TestResponse {
        self.request(Method::PUT, path, token, Some(body), &[]).await
    }

    pub async fn delete(&self, path: &str, token: Option<&str>) -> TestResponse {
        self.request(Method::DELETE, path, token, None, &[]).await
    }

    /// A request with extra headers, for correlation ids and CORS preflights.
    pub async fn request(
        &self,
        method: Method,
        path: &str,
        token: Option<&str>,
        body: Option<Value>,
        headers: &[(&str, &str)],
    ) -> TestResponse {
        let mut builder = Request::builder().method(method).uri(path);
        if let Some(token) = token {
            builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let body = match body {
            Some(body) => {
                builder = builder.header(header::CONTENT_TYPE, "application/json");
                Body::from(body.to_string())
            }
            None => Body::empty(),
        };
        let mut request = builder.body(body).unwrap();
        // A peer address, as the real server provides, for the token lockout's IP key.
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50000))));

        let response = self.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
        TestResponse {
            status,
            headers,
            text: String::from_utf8_lossy(&bytes).into_owned(),
        }
    }
}

/// One response, with the assertions feature tests repeat.
pub struct TestResponse {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub text: String,
}

impl TestResponse {
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.text).unwrap_or_else(|_| panic!("not JSON ({}): {}", self.status, self.text))
    }

    pub fn assert_status(&self, status: StatusCode) -> &Self {
        assert_eq!(self.status, status, "body: {}", self.text);
        self
    }

    pub fn assert_ok(&self) -> &Self {
        self.assert_status(StatusCode::OK)
    }

    pub fn assert_created(&self) -> &Self {
        self.assert_status(StatusCode::CREATED)
    }

    pub fn assert_no_content(&self) -> &Self {
        self.assert_status(StatusCode::NO_CONTENT)
    }

    pub fn assert_unauthorized(&self) -> &Self {
        self.assert_status(StatusCode::UNAUTHORIZED)
    }

    pub fn assert_forbidden(&self) -> &Self {
        self.assert_status(StatusCode::FORBIDDEN)
    }

    pub fn assert_not_found(&self) -> &Self {
        self.assert_status(StatusCode::NOT_FOUND)
    }

    /// A `422` naming exactly these fields, as the reference's `assert_invalid` checks.
    pub fn assert_invalid(&self, fields: &[&str]) -> &Self {
        self.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
        let errors = self.json()["errors"].clone();
        let mut named: Vec<&str> = errors
            .as_object()
            .unwrap_or_else(|| panic!("no errors object: {}", self.text))
            .keys()
            .map(String::as_str)
            .collect();
        named.sort_unstable();
        let mut expected = fields.to_vec();
        expected.sort_unstable();
        assert_eq!(named, expected, "body: {}", self.text);
        self
    }

    pub fn assert_json_path(&self, path: &str, expected: impl Into<Value>) -> &Self {
        let mut current = self.json();
        for part in path.split('.') {
            current = match part.parse::<usize>() {
                Ok(index) => current[index].clone(),
                Err(_) => current[part].clone(),
            };
        }
        assert_eq!(current, expected.into(), "at {path}, body: {}", self.text);
        self
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|value| value.to_str().ok())
    }
}

/// Every `Set-Cookie` header a response carries, as text.
pub fn set_cookie_headers(response: &TestResponse) -> Vec<String> {
    response
        .headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok().map(str::to_owned))
        .collect()
}

/// The full `Set-Cookie` header setting cookie `name`, when the response sets it.
pub fn set_cookie_header(response: &TestResponse, name: &str) -> Option<String> {
    set_cookie_headers(response)
        .into_iter()
        .find(|header| header.starts_with(&format!("{name}=")))
}

/// The `name=value` pair a response sets for cookie `name`, ready to send back
/// in a `Cookie` header, when the response sets it.
pub fn cookie_pair(response: &TestResponse, name: &str) -> Option<String> {
    set_cookie_header(response, name).map(|header| header.split(';').next().unwrap_or_default().trim().to_owned())
}

/// The value half of a `name=value` cookie pair.
pub fn cookie_value(pair: &str) -> &str {
    pair.split_once('=').map(|(_, value)| value).unwrap_or_default()
}

// cleanstack:web:start
/// The CSRF handshake a browser makes before posting to a web route: a safe
/// `GET /login` opens (or reuses) the guest session and answers with the
/// session cookie plus the JS-readable `XSRF-TOKEN` cookie. Returns the
/// combined `Cookie` header to send back and the token to echo in the
/// `X-XSRF-TOKEN` (or `X-CSRF-TOKEN`) header.
pub async fn csrf_handshake(app: &TestApp) -> (String, String) {
    let response = app.get("/login").await;
    assert!(
        response.status.is_success(),
        "GET /login succeeds ({}): {}",
        response.status,
        response.text
    );
    let xsrf = cookie_pair(&response, "XSRF-TOKEN").unwrap_or_else(|| {
        panic!(
            "GET /login sets the XSRF-TOKEN cookie: {:?}",
            set_cookie_headers(&response)
        )
    });
    let token = cookie_value(&xsrf).to_owned();
    assert!(!token.is_empty(), "the XSRF-TOKEN cookie carries a token: {xsrf}");
    let session = set_cookie_headers(&response)
        .into_iter()
        .find(|header| header.to_lowercase().contains("httponly") && !header.starts_with("XSRF-TOKEN="))
        .map(|header| header.split(';').next().unwrap_or_default().trim().to_owned())
        .unwrap_or_else(|| {
            panic!(
                "GET /login sets the guest session cookie: {:?}",
                set_cookie_headers(&response)
            )
        });
    (format!("{session}; {xsrf}"), token)
}

/// The `XSRF-TOKEN` value inside a combined `Cookie` header built by
/// [`csrf_handshake`] or a login, for echoing back as a CSRF header.
pub fn xsrf_token_from_cookie(cookie: &str) -> String {
    cookie
        .split(';')
        .map(str::trim)
        .find_map(|pair| pair.strip_prefix("XSRF-TOKEN="))
        .unwrap_or_else(|| panic!("no XSRF-TOKEN pair in the cookie header: {cookie}"))
        .to_owned()
}
// cleanstack:web:end
