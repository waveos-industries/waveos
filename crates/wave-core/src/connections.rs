use crate::{
    Error, Result,
    extensions::{
        manifest::{InputKind, McpServer, Transport, references},
        mcp_probe::{McpToolInfo, probe_server},
        oauth,
        registry::ExtensionRecord,
        secrets::SecretStore,
    },
    runs::variant,
    store::{Store, validate_id},
};
use serde::{Deserialize, Serialize};
use sqlx::{Row, sqlite::SqliteRow};
use std::{collections::BTreeSet, time::Duration};

const DISCOVERY_TIMEOUT: Duration = Duration::from_secs(10);
const SELECT: &str = "SELECT profile_id, id, extension_id, server_name, auth_mode, status, scopes, \
     credential_ref, disabled, revision, updated_at FROM connections";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthMode {
    Oauth,
    Environment,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionState {
    Disconnected,
    Connected,
    Expired,
    Degraded,
    Unsupported,
}

impl ConnectionState {
    fn name(self) -> &'static str {
        match self {
            Self::Disconnected => "disconnected",
            Self::Connected => "connected",
            Self::Expired => "expired",
            Self::Degraded => "degraded",
            Self::Unsupported => "unsupported",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectionBinding {
    pub profile_id: String,
    pub id: String,
    pub extension: String,
    pub server: String,
    #[serde(default)]
    pub required_scopes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Connection {
    pub profile_id: String,
    pub id: String,
    pub extension: String,
    pub server: String,
    pub auth_mode: AuthMode,
    pub status: ConnectionState,
    pub required_scopes: Vec<String>,
    pub credential_ref: Option<String>,
    pub disabled: bool,
    pub revision: u64,
    pub updated_at: String,
}

impl Connection {
    pub fn runtime_name(&self) -> String {
        format!("{}-{}", self.extension, self.server)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectionStatus {
    pub connection: Connection,
    pub state: ConnectionState,
    pub guidance: String,
    pub granted_scopes: Vec<String>,
    pub expires_at: Option<i64>,
    pub tools: Vec<McpToolInfo>,
}

pub type ConnectedTool = McpToolInfo;

#[derive(Debug, Default)]
pub struct Exposure {
    pub hidden: BTreeSet<String>,
    pub bound: BTreeSet<String>,
}

#[derive(Clone)]
pub struct ConnectionService {
    store: Store,
    secrets: SecretStore,
}

struct Credentials {
    blocked: Option<(ConnectionState, String)>,
    granted_scopes: Vec<String>,
    expires_at: Option<i64>,
}

impl ConnectionService {
    pub fn new(store: Store, secrets: SecretStore) -> Self {
        Self { store, secrets }
    }

    pub async fn bind(&self, request: ConnectionBinding) -> Result<Connection> {
        validate_id(&request.profile_id)?;
        validate_id(&request.id)?;
        self.store.profile(&request.profile_id).await?;
        let record = self.store.extension(&request.extension).await?;
        if !self
            .store
            .is_enabled(&record.name, &request.profile_id)
            .await?
        {
            return Err(Error::Invalid(format!(
                "Extension {} is not enabled for this profile",
                record.name
            )));
        }
        let server = declared(&record, &request.server)?;
        let mode = auth_mode(&record, server)?;
        if !request.required_scopes.is_empty() && mode != AuthMode::Oauth {
            return Err(Error::Invalid(
                "Scopes can only be required on an OAuth connection".into(),
            ));
        }
        if request.required_scopes.iter().any(|scope| {
            scope.is_empty() || scope.len() > 200 || scope.contains(char::is_whitespace)
        }) {
            return Err(Error::Invalid("Invalid OAuth scope".into()));
        }
        let credential_ref = (mode == AuthMode::Oauth)
            .then(|| oauth::token_key(&request.profile_id, &record.name, &request.server));
        let result = sqlx::query(
            "INSERT INTO connections (profile_id, id, extension_id, server_name, auth_mode, status, \
             scopes, credential_ref) VALUES (?, ?, ?, ?, ?, 'disconnected', ?, ?) \
             ON CONFLICT (profile_id, id) DO UPDATE SET extension_id = excluded.extension_id, \
             server_name = excluded.server_name, auth_mode = excluded.auth_mode, \
             status = 'disconnected', scopes = excluded.scopes, \
             credential_ref = excluded.credential_ref, disabled = 0, \
             revision = revision + 1, updated_at = CURRENT_TIMESTAMP",
        )
        .bind(&request.profile_id)
        .bind(&request.id)
        .bind(&record.name)
        .bind(&request.server)
        .bind(mode_name(mode))
        .bind(serde_json::to_string(&request.required_scopes)?)
        .bind(credential_ref)
        .execute(self.store.writer())
        .await;
        if let Err(error) = result {
            return Err(match &error {
                sqlx::Error::Database(database) if database.is_unique_violation() => {
                    Error::Conflict("This server already has a connection in this profile".into())
                }
                _ => Error::Database(error),
            });
        }
        self.store.touch();
        self.get(&request.profile_id, &request.id).await
    }

    pub async fn get(&self, profile_id: &str, id: &str) -> Result<Connection> {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "{SELECT} WHERE profile_id = ? AND id = ?"
        )))
        .bind(profile_id)
        .bind(id)
        .fetch_optional(self.store.reader())
        .await?
        .as_ref()
        .map(connection_row)
        .transpose()?
        .ok_or_else(|| Error::NotFound(format!("Unknown connection: {id}")))
    }

    pub async fn list(&self, profile_id: &str) -> Result<Vec<Connection>> {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "{SELECT} WHERE profile_id = ? ORDER BY id"
        )))
        .bind(profile_id)
        .fetch_all(self.store.reader())
        .await?
        .iter()
        .map(connection_row)
        .collect()
    }

    pub async fn inspect(&self, profile_id: &str, id: &str) -> Result<ConnectionStatus> {
        let connection = self.get(profile_id, id).await?;
        let credentials = self.credentials(&connection).await?;
        let mut tools = Vec::new();
        let (state, guidance) = match credentials.blocked {
            Some(blocked) => blocked,
            None => match self.discover(&connection).await {
                Ok(found) => {
                    tools = found;
                    (ConnectionState::Connected, "Connected".to_owned())
                }
                Err(error) => (ConnectionState::Degraded, error.to_string()),
            },
        };
        sqlx::query(
            "UPDATE connections SET status = ?, updated_at = CURRENT_TIMESTAMP \
             WHERE profile_id = ? AND id = ? AND revision = ? AND status <> ?",
        )
        .bind(state.name())
        .bind(profile_id)
        .bind(id)
        .bind(i64::try_from(connection.revision).unwrap_or(i64::MAX))
        .bind(state.name())
        .execute(self.store.writer())
        .await?;
        Ok(ConnectionStatus {
            connection: self.get(profile_id, id).await?,
            state,
            guidance,
            granted_scopes: credentials.granted_scopes,
            expires_at: credentials.expires_at,
            tools,
        })
    }

    pub async fn usable(&self, profile_id: &str, id: &str) -> Result<Connection> {
        let connection = self.get(profile_id, id).await?;
        match self.credentials(&connection).await?.blocked {
            Some((_, guidance)) => Err(Error::Invalid(format!(
                "Connection {id} is unavailable: {guidance}"
            ))),
            None => Ok(connection),
        }
    }

    pub async fn tools(&self, profile_id: &str, id: &str) -> Result<Vec<ConnectedTool>> {
        let connection = self.usable(profile_id, id).await?;
        self.discover(&connection).await
    }

    pub async fn disconnect(&self, profile_id: &str, id: &str) -> Result<()> {
        let connection = self.get(profile_id, id).await?;
        sqlx::query(
            "UPDATE connections SET disabled = 1, status = 'disconnected', revision = revision + 1, \
             updated_at = CURRENT_TIMESTAMP WHERE profile_id = ? AND id = ?",
        )
        .bind(profile_id)
        .bind(id)
        .execute(self.store.writer())
        .await?;
        self.store.touch();
        if connection.auth_mode == AuthMode::Oauth {
            oauth::disconnect(
                profile_id,
                &connection.extension,
                &connection.server,
                &self.secrets,
            )
            .await?;
        }
        Ok(())
    }

    pub async fn exposure(&self, profile_id: &str, bound: &[String]) -> Result<Exposure> {
        let mut exposure = Exposure::default();
        for id in bound {
            exposure
                .bound
                .insert(self.usable(profile_id, id).await?.runtime_name());
        }
        for connection in self.list(profile_id).await? {
            let name = connection.runtime_name();
            if !exposure.bound.contains(&name) {
                exposure.hidden.insert(name);
            }
        }
        Ok(exposure)
    }

    async fn discover(&self, connection: &Connection) -> Result<Vec<McpToolInfo>> {
        let probe = probe_server(
            &self.store,
            &connection.extension,
            &connection.server,
            &connection.profile_id,
            &self.secrets,
            DISCOVERY_TIMEOUT,
        )
        .await?;
        if probe.ok {
            Ok(probe.tools)
        } else {
            Err(Error::Invalid(
                probe
                    .error
                    .unwrap_or_else(|| "Tool discovery failed".into()),
            ))
        }
    }

    async fn credentials(&self, connection: &Connection) -> Result<Credentials> {
        let blocked = |state, guidance: String| Credentials {
            blocked: Some((state, guidance)),
            granted_scopes: Vec::new(),
            expires_at: None,
        };
        if connection.disabled {
            return Ok(blocked(
                ConnectionState::Disconnected,
                "Disconnected; bind it again to reconnect".into(),
            ));
        }
        if !self
            .store
            .is_enabled(&connection.extension, &connection.profile_id)
            .await?
        {
            return Ok(blocked(
                ConnectionState::Degraded,
                "The extension is not enabled for this profile".into(),
            ));
        }
        if connection.auth_mode != AuthMode::Oauth {
            return Ok(Credentials {
                blocked: None,
                granted_scopes: Vec::new(),
                expires_at: None,
            });
        }
        if !self.secrets.writable() {
            return Ok(blocked(
                ConnectionState::Unsupported,
                "No system secret store on this platform; OAuth cannot be persisted".into(),
            ));
        }
        let status = oauth::status(
            &connection.profile_id,
            &connection.extension,
            &connection.server,
            &self.secrets,
        )
        .await?;
        let missing: Vec<&str> = connection
            .required_scopes
            .iter()
            .filter(|scope| !status.scopes.contains(scope))
            .map(String::as_str)
            .collect();
        let problem = if status.status == "disconnected" {
            Some((
                ConnectionState::Disconnected,
                "Not authorized yet; start the OAuth connection".to_owned(),
            ))
        } else if status.status == "expired" && !status.refreshable {
            Some((
                ConnectionState::Expired,
                "Access expired; reconnect the account".to_owned(),
            ))
        } else if !missing.is_empty() {
            Some((
                ConnectionState::Degraded,
                format!(
                    "Required scopes are no longer granted: {}",
                    missing.join(", ")
                ),
            ))
        } else {
            None
        };
        Ok(Credentials {
            blocked: problem,
            granted_scopes: status.scopes,
            expires_at: status.expires_at,
        })
    }
}

fn declared<'a>(record: &'a ExtensionRecord, server: &str) -> Result<&'a McpServer> {
    record
        .manifest
        .mcp_servers
        .iter()
        .find(|declared| declared.name == server)
        .ok_or_else(|| Error::Invalid(format!("Unknown MCP server: {}/{server}", record.name)))
}

fn auth_mode(record: &ExtensionRecord, server: &McpServer) -> Result<AuthMode> {
    if server.auth.is_some() {
        return Ok(AuthMode::Oauth);
    }
    let templates: Vec<&String> = match &server.transport {
        Transport::Stdio { command, env } => command.iter().chain(env.values()).collect(),
        Transport::Http { headers, .. } => headers.values().collect(),
    };
    for template in templates {
        for id in references(template)? {
            if record
                .manifest
                .input(id)
                .is_some_and(|input| input.kind == InputKind::Secret)
            {
                return Ok(AuthMode::Environment);
            }
        }
    }
    Ok(AuthMode::None)
}

fn mode_name(mode: AuthMode) -> &'static str {
    match mode {
        AuthMode::Oauth => "oauth",
        AuthMode::Environment => "environment",
        AuthMode::None => "none",
    }
}

fn connection_row(row: &SqliteRow) -> Result<Connection> {
    Ok(Connection {
        profile_id: row.try_get("profile_id")?,
        id: row.try_get("id")?,
        extension: row.try_get("extension_id")?,
        server: row.try_get("server_name")?,
        auth_mode: variant(row.try_get("auth_mode")?)?,
        status: variant(row.try_get("status")?)?,
        required_scopes: serde_json::from_str(row.try_get("scopes")?)?,
        credential_ref: row.try_get("credential_ref")?,
        disabled: row.try_get::<i64, _>("disabled")? == 1,
        revision: row.try_get::<i64, _>("revision")?.unsigned_abs(),
        updated_at: row.try_get("updated_at")?,
    })
}
