use crate::{
    Error, Result,
    config::{Config, Model, Transport},
    domain::Tier,
    extensions::{manifest::confined, registry::ALL_PROFILES},
    store::{Store, validate_id},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{Row, SqliteConnection, sqlite::SqliteRow};
use std::{collections::BTreeMap, path::Path};

pub const SCHEMA_VERSION: u32 = 1;
const MAX_NAME_CHARS: usize = 200;
const MAX_INSTRUCTION_BYTES: usize = 16_384;
const MAX_REFERENCES: usize = 64;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limits {
    pub max_attempts: Option<u32>,
    pub timeout_secs: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ToolPolicy {
    pub allowed: Option<Vec<String>>,
    pub required: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentDefinition {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub tier: Tier,
    pub model: Model,
    #[serde(default)]
    pub instructions: String,
    #[serde(default)]
    pub skills: Option<Vec<String>>,
    #[serde(default)]
    pub mcp_servers: Option<Vec<String>>,
    #[serde(default)]
    pub connections: Option<Vec<String>>,
    #[serde(default)]
    pub tool_policy: ToolPolicy,
    #[serde(default)]
    pub limits: Limits,
}

impl AgentDefinition {
    pub fn new(id: &str, name: &str, model: Model) -> Self {
        Self {
            id: id.to_owned(),
            name: name.to_owned(),
            description: String::new(),
            tier: Tier::Deep,
            model,
            instructions: String::new(),
            skills: None,
            mcp_servers: None,
            connections: None,
            tool_policy: ToolPolicy::default(),
            limits: Limits::default(),
        }
    }

    pub fn validate(&self) -> Result<()> {
        validate_id(&self.id)?;
        if matches!(self.id.as_str(), "fast" | "deep") {
            return Err(Error::Invalid(
                "The fast and deep tiers are configured in waveos.toml".into(),
            ));
        }
        if self.name.trim().is_empty() || self.name.chars().count() > MAX_NAME_CHARS {
            return Err(Error::Invalid("Agent name is required".into()));
        }
        if self.description.len() > MAX_INSTRUCTION_BYTES
            || self.instructions.len() > MAX_INSTRUCTION_BYTES
        {
            return Err(Error::Invalid("Agent instructions are too long".into()));
        }
        let mut config = Config::default();
        config.models.deep = self.model.clone();
        config.validate()?;
        for reference in self.skills.iter().flatten() {
            let valid = reference.split_once('/').is_some_and(|(extension, skill)| {
                validate_id(extension).is_ok() && validate_id(skill).is_ok()
            });
            if !valid {
                return Err(Error::Invalid(format!(
                    "Skill reference must be extension/skill: {reference}"
                )));
            }
        }
        for server in self.mcp_servers.iter().flatten() {
            if server.is_empty() || server.len() > 161 {
                return Err(Error::Invalid(format!("Invalid MCP server: {server}")));
            }
        }
        for connection in self.connections.iter().flatten() {
            validate_id(connection)?;
        }
        for pattern in self.tool_policy.allowed.iter().flatten() {
            if pattern.trim().is_empty() || pattern.len() > 200 {
                return Err(Error::Invalid("Invalid tool pattern".into()));
            }
        }
        let references = [&self.skills, &self.mcp_servers, &self.tool_policy.allowed];
        if references
            .iter()
            .any(|list| list.as_ref().is_some_and(|l| l.len() > MAX_REFERENCES))
        {
            return Err(Error::Invalid("Agent declares too many references".into()));
        }
        if self.tool_policy.required && self.tool_policy.allowed.is_none() {
            return Err(Error::Invalid(
                "A required tool policy needs an explicit allowed list".into(),
            ));
        }
        if self.limits.max_attempts == Some(0) || self.limits.timeout_secs == Some(0) {
            return Err(Error::Invalid("Agent limits must be positive".into()));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentRevision {
    pub profile_id: String,
    pub revision: u64,
    pub digest: String,
    pub created_at: String,
    #[serde(flatten)]
    pub definition: AgentDefinition,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Enforcement {
    NotRestricted,
    Advisory,
    Enforced,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EffectivePolicy {
    pub max_attempts: u32,
    pub timeout_secs: u64,
    pub strict_budget: bool,
    pub allowed_tools: Option<Vec<String>>,
    pub tools: Enforcement,
    pub budget: Enforcement,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceDigest {
    pub reference: String,
    pub digest: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedAgent {
    pub agent_id: String,
    pub revision: u64,
    pub digest: String,
    pub tier: Tier,
    pub model: Model,
    pub instructions: String,
    pub skills: Option<Vec<String>>,
    pub mcp_servers: Option<Vec<String>>,
    pub connections: Option<Vec<String>>,
    pub resources: Vec<ResourceDigest>,
    pub policy: EffectivePolicy,
    pub diagnostics: Vec<String>,
}

#[derive(Clone)]
pub struct AgentService {
    store: Store,
}

const SELECT_REVISION: &str = "SELECT d.profile_id, d.revision, d.digest, d.payload, d.created_at \
     FROM agent_definitions d";

impl AgentService {
    pub fn new(store: Store) -> Self {
        Self { store }
    }

    pub async fn publish(
        &self,
        profile_id: &str,
        definition: AgentDefinition,
        expected_revision: Option<u64>,
    ) -> Result<AgentRevision> {
        crate::extensions::registry::validate_profile_scope(profile_id)?;
        definition.validate()?;
        if profile_id != ALL_PROFILES {
            self.store.profile(profile_id).await?;
        }
        let mut tx = self.store.writer().begin_with("BEGIN IMMEDIATE").await?;
        publish_on(
            &mut tx,
            profile_id,
            &definition,
            expected_revision.map(|value| i64::try_from(value).unwrap_or(-1)),
        )
        .await?;
        tx.commit().await?;
        self.store.touch();
        self.get(profile_id, &definition.id)
            .await?
            .ok_or_else(|| Error::NotFound(format!("Unknown agent: {}", definition.id)))
    }

    pub async fn get(&self, profile_id: &str, id: &str) -> Result<Option<AgentRevision>> {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "{SELECT_REVISION} JOIN agent_active a ON a.profile_id = d.profile_id \
             AND a.id = d.id AND a.revision = d.revision \
             WHERE d.id = ? AND d.profile_id IN (?, '') ORDER BY d.profile_id DESC LIMIT 1"
        )))
        .bind(id)
        .bind(profile_id)
        .fetch_optional(self.store.reader())
        .await?
        .as_ref()
        .map(revision_row)
        .transpose()
    }

    pub async fn list(&self, profile_id: &str) -> Result<Vec<AgentRevision>> {
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "{SELECT_REVISION} JOIN agent_active a ON a.profile_id = d.profile_id \
             AND a.id = d.id AND a.revision = d.revision \
             WHERE d.profile_id IN (?, '') ORDER BY d.id, d.profile_id"
        )))
        .bind(profile_id)
        .fetch_all(self.store.reader())
        .await?;
        let mut agents = BTreeMap::new();
        for row in &rows {
            let revision = revision_row(row)?;
            agents.insert(revision.definition.id.clone(), revision);
        }
        Ok(agents.into_values().collect())
    }

    pub async fn history(&self, profile_id: &str, id: &str) -> Result<Vec<AgentRevision>> {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "{SELECT_REVISION} WHERE d.id = ? AND d.profile_id IN (?, '') \
             ORDER BY d.profile_id, d.revision"
        )))
        .bind(id)
        .bind(profile_id)
        .fetch_all(self.store.reader())
        .await?
        .iter()
        .map(revision_row)
        .collect()
    }

    pub async fn archive(&self, profile_id: &str, id: &str) -> Result<()> {
        let current = self
            .get(profile_id, id)
            .await?
            .ok_or_else(|| Error::NotFound(format!("Unknown agent: {id}")))?;
        let mut tx = self.store.writer().begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query("DELETE FROM agent_active WHERE profile_id = ? AND id = ?")
            .bind(&current.profile_id)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "UPDATE agent_definitions SET archived_at = CURRENT_TIMESTAMP \
             WHERE profile_id = ? AND id = ? AND archived_at IS NULL",
        )
        .bind(&current.profile_id)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        self.store.touch();
        Ok(())
    }

    pub async fn resolve(
        &self,
        profile_id: &str,
        agent_id: &str,
        config: &Config,
    ) -> Result<ResolvedAgent> {
        let current = self
            .get(profile_id, agent_id)
            .await?
            .ok_or_else(|| Error::Invalid(format!("Selected agent does not exist: {agent_id}")))?;
        let definition = current.definition;
        let mut candidate = config.clone();
        candidate.models.deep = definition.model.clone();
        candidate.validate()?;
        let extensions = self.store.enabled_extensions(profile_id).await?;
        let mut resources = Vec::new();
        for reference in definition.skills.iter().flatten() {
            let missing = || {
                Error::Invalid(format!(
                    "Agent {agent_id} requires skill {reference}, which is not enabled for this profile"
                ))
            };
            let (extension, name) = reference.split_once('/').ok_or_else(missing)?;
            let record = extensions
                .iter()
                .find(|record| record.name == extension)
                .ok_or_else(missing)?;
            let skill = record
                .manifest
                .skills
                .iter()
                .find(|skill| skill.name == name)
                .ok_or_else(missing)?;
            let root = Path::new(&record.root_path).canonicalize()?;
            let content = std::fs::read(confined(&root, &skill.path)?.join("SKILL.md"))?;
            resources.push(ResourceDigest {
                reference: reference.clone(),
                digest: format!("{:x}", Sha256::digest(&content)),
            });
        }
        for server in definition.mcp_servers.iter().flatten() {
            let available = extensions.iter().any(|record| {
                record
                    .manifest
                    .mcp_servers
                    .iter()
                    .any(|declared| &format!("{}-{}", record.name, declared.name) == server)
            });
            if !available {
                return Err(Error::Invalid(format!(
                    "Agent {agent_id} requires MCP server {server}, which is not enabled for this profile"
                )));
            }
        }
        for connection in definition.connections.iter().flatten() {
            let bound: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM connections \
                 WHERE profile_id = ? AND id = ? AND disabled = 0)",
            )
            .bind(profile_id)
            .bind(connection)
            .fetch_one(self.store.reader())
            .await?;
            if !bound {
                return Err(Error::Invalid(format!(
                    "Agent {agent_id} requires connection {connection}, which is not connected in this profile"
                )));
            }
        }
        let acp = definition.model.transport == Transport::Acp;
        let mut diagnostics = Vec::new();
        let tools = match (&definition.tool_policy.allowed, acp) {
            (None, _) => Enforcement::NotRestricted,
            (Some(_), false) => Enforcement::Enforced,
            (Some(_), true) if definition.tool_policy.required => {
                return Err(Error::Invalid(format!(
                    "Agent {agent_id} requires an enforced tool restriction, which ACP cannot guarantee"
                )));
            }
            (Some(_), true) => {
                diagnostics.push(
                    "Tool restriction is advisory: an ACP agent may run tools without asking WaveOS"
                        .into(),
                );
                Enforcement::Advisory
            }
        };
        let policy = EffectivePolicy {
            max_attempts: definition
                .limits
                .max_attempts
                .map_or(config.policy.max_attempts, |limit| {
                    limit.min(config.policy.max_attempts)
                }),
            timeout_secs: definition
                .limits
                .timeout_secs
                .map_or(config.policy.timeout_secs, |limit| {
                    limit.min(config.policy.timeout_secs)
                }),
            strict_budget: config.policy.strict_budget,
            allowed_tools: definition.tool_policy.allowed.clone(),
            tools,
            budget: if acp {
                Enforcement::Advisory
            } else {
                Enforcement::Enforced
            },
        };
        Ok(ResolvedAgent {
            agent_id: agent_id.to_owned(),
            revision: current.revision,
            digest: current.digest,
            tier: definition.tier,
            model: definition.model,
            instructions: definition.instructions,
            skills: definition.skills,
            mcp_servers: definition.mcp_servers,
            connections: definition.connections,
            resources,
            policy,
            diagnostics,
        })
    }
}

pub(crate) async fn publish_on(
    connection: &mut SqliteConnection,
    profile_id: &str,
    definition: &AgentDefinition,
    expected_revision: Option<i64>,
) -> Result<()> {
    let payload = serde_json::to_string(definition)?;
    let digest = format!("{:x}", Sha256::digest(payload.as_bytes()));
    let active: Option<i64> =
        sqlx::query_scalar("SELECT revision FROM agent_active WHERE profile_id = ? AND id = ?")
            .bind(profile_id)
            .bind(&definition.id)
            .fetch_optional(&mut *connection)
            .await?;
    if active != expected_revision {
        return Err(Error::Conflict(format!(
            "Agent {} was changed; reload it before publishing",
            definition.id
        )));
    }
    let revision: i64 = sqlx::query_scalar(
        "INSERT INTO agent_definitions (profile_id, id, revision, schema_version, payload, digest) \
         VALUES (?1, ?2, \
             (SELECT COALESCE(MAX(revision), 0) + 1 FROM agent_definitions \
              WHERE profile_id = ?1 AND id = ?2), ?3, ?4, ?5) \
         RETURNING revision",
    )
    .bind(profile_id)
    .bind(&definition.id)
    .bind(SCHEMA_VERSION)
    .bind(&payload)
    .bind(&digest)
    .fetch_one(&mut *connection)
    .await?;
    sqlx::query(
        "INSERT INTO agent_active (profile_id, id, revision) VALUES (?, ?, ?) \
         ON CONFLICT (profile_id, id) DO UPDATE SET revision = excluded.revision",
    )
    .bind(profile_id)
    .bind(&definition.id)
    .bind(revision)
    .execute(connection)
    .await?;
    Ok(())
}

impl Store {
    pub(crate) async fn import_agent_documents(&self) -> Result<()> {
        let agents = AgentService::new(self.clone());
        for (key, payload) in self.keyed_documents("agents").await? {
            let Ok(mut definition) = serde_json::from_str::<AgentDefinition>(&payload) else {
                continue;
            };
            definition.id = key.clone();
            if definition.validate().is_err() {
                continue;
            }
            match agents.publish(ALL_PROFILES, definition, None).await {
                Ok(_) | Err(Error::Conflict(_)) => {
                    self.delete_document("agents", &key).await?;
                }
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    pub async fn agent_credential_envs(&self) -> Result<Vec<String>> {
        Ok(sqlx::query_scalar(
            "SELECT DISTINCT json_extract(payload, '$.model.api_key_env') FROM agent_definitions \
             WHERE json_extract(payload, '$.model.api_key_env') IS NOT NULL",
        )
        .fetch_all(self.reader())
        .await?)
    }
}

fn revision_row(row: &SqliteRow) -> Result<AgentRevision> {
    Ok(AgentRevision {
        profile_id: row.try_get("profile_id")?,
        revision: row.try_get::<i64, _>("revision")?.unsigned_abs(),
        digest: row.try_get("digest")?,
        created_at: row.try_get("created_at")?,
        definition: serde_json::from_str(row.try_get("payload")?)?,
    })
}
