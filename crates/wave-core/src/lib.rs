pub mod agent_instances;
pub mod agents;
pub mod automations;
pub mod budget;
pub mod checkins;
pub mod clock;
pub mod config;
pub mod connections;
pub mod context;
pub mod contracts;
pub mod delegation;
pub mod domain;
pub mod engine;
pub mod events;
pub mod extensions;
pub mod fork;
pub mod handoff;
#[cfg(unix)]
pub mod ipc;
pub mod loops;
pub mod marketplace;
pub mod me;
pub mod memory;
mod migrations;
pub mod net;
pub mod planning;
pub mod process;
pub mod profile;
pub mod project;
pub mod provider;
pub mod provider_usage;
pub mod redaction;
pub mod rewind;
pub mod router;
pub mod runs;
pub mod runtime_auth;
pub mod runtimes;
pub mod security;
pub mod sessions;
pub mod steer;
pub mod store;
pub mod supervision;
pub mod workspace;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Conflict(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    #[error(transparent)]
    Config(#[from] toml::de::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    Invalid,
    NotFound,
    Conflict,
    Internal,
}

impl Error {
    pub fn kind(&self) -> ErrorKind {
        match self {
            Self::Invalid(_) => ErrorKind::Invalid,
            Self::NotFound(_) | Self::Database(sqlx::Error::RowNotFound) => ErrorKind::NotFound,
            Self::Io(error) if error.kind() == std::io::ErrorKind::NotFound => ErrorKind::NotFound,
            Self::Conflict(_) => ErrorKind::Conflict,
            Self::Io(_) | Self::Json(_) | Self::Database(_) | Self::Config(_) => {
                ErrorKind::Internal
            }
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;
