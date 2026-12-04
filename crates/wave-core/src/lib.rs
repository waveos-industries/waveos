pub mod config;
pub mod context;
pub mod domain;
pub mod engine;
pub mod extensions;
#[cfg(unix)]
pub mod ipc;
pub mod marketplace;
mod migrations;
pub mod planning;
pub mod process;
pub mod profile;
pub mod project;
pub mod provider;
pub mod redaction;
pub mod router;
pub mod store;
pub mod workspace;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    #[error(transparent)]
    Config(#[from] toml::de::Error),
}

pub type Result<T> = std::result::Result<T, Error>;
