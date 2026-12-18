//! Configuration from the environment, loaded from `.env` when present (ADR 0008).

use std::env;
use std::net::SocketAddr;

/// What the foundation reads from the environment. Contexts add their own settings beside these.
#[derive(Debug, Clone)]
pub struct Config {
    /// The application's name, shown in the API documentation.
    pub name: String,
    /// Where the web server listens.
    pub addr: SocketAddr,
    /// The PostgreSQL connection string; `None` until a database is configured, so the
    /// foundation runs and its health endpoint answers before one exists.
    pub database_url: Option<String>,
}

impl Config {
    /// Loads `.env` if there is one, then reads the environment.
    pub fn from_env() -> Result<Self, String> {
        let _ = dotenvy::dotenv();
        Self::from_vars(|key| env::var(key).ok())
    }

    fn from_vars(var: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let addr = var("APP_ADDR").unwrap_or_else(|| "127.0.0.1:8000".to_owned());
        Ok(Self {
            name: var("APP_NAME").unwrap_or_else(|| "Axum Clean".to_owned()),
            addr: addr
                .parse()
                .map_err(|_| format!("APP_ADDR=`{addr}` is not an address such as 127.0.0.1:8000"))?,
            database_url: var("DATABASE_URL").filter(|url| !url.trim().is_empty()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Config;

    #[test]
    fn defaults_need_no_environment() {
        let config = Config::from_vars(|_| None).unwrap();
        assert_eq!(config.addr.to_string(), "127.0.0.1:8000");
        assert!(config.database_url.is_none());
    }

    #[test]
    fn a_bad_address_is_refused_by_name() {
        let error = Config::from_vars(|key| (key == "APP_ADDR").then(|| "nowhere".to_owned())).unwrap_err();
        assert!(error.contains("APP_ADDR"), "{error}");
    }
}
