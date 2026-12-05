use crate::{
    Error, Result,
    agents::{AgentDefinition, AgentService},
    config::{Config, Transport},
    context::{is_protected, project_file},
    store::{Store, validate_id},
};
use serde::{Deserialize, Serialize};
use sqlx::{Row, sqlite::SqliteRow};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

const MAX_SOURCES: usize = 8;
const SELECT_INSTANCE: &str = "SELECT id, profile_id, agent_id, definition_revision, sources, \
     verify, interval_secs, per_check_micros, daily_micros, enabled, next_check, cursor \
     FROM agent_instances";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstanceInput {
    pub id: String,
    pub agent_id: String,
    pub sources: Vec<String>,
    pub verify: Vec<String>,
    pub interval_secs: u64,
    pub per_check_micros: u64,
    pub daily_micros: u64,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentInstance {
    pub id: String,
    pub profile_id: String,
    pub agent_id: String,
    pub definition_revision: u64,
    pub sources: Vec<String>,
    pub verify: Vec<String>,
    pub interval_secs: u64,
    pub per_check_micros: u64,
    pub daily_micros: u64,
    pub enabled: bool,
    pub next_check: u64,
    pub cursor: BTreeMap<String, String>,
}

#[derive(Clone)]
pub struct InstanceService {
    root: PathBuf,
    config: Config,
    store: Store,
}

impl InstanceService {
    pub fn new(root: PathBuf, config: Config, store: Store) -> Self {
        Self {
            root,
            config,
            store,
        }
    }

    pub async fn put(&self, input: InstanceInput, now: u64) -> Result<AgentInstance> {
        validate_id(&input.id)?;
        validate_id(&input.agent_id)?;
        if input.sources.is_empty() || input.sources.len() > MAX_SOURCES {
            return Err(Error::Invalid(
                "Approve between 1 and 8 project paths as sources".into(),
            ));
        }
        for source in &input.sources {
            check_source(&self.root, source)?;
        }
        if input
            .verify
            .first()
            .is_none_or(|program| program.trim().is_empty())
        {
            return Err(Error::Invalid(
                "Set the verification argv used by approved proposals".into(),
            ));
        }
        if !(60..=86_400).contains(&input.interval_secs)
            || input.per_check_micros == 0
            || input.daily_micros < input.per_check_micros
        {
            return Err(Error::Invalid(
                "Use an interval of 60 to 86400 seconds and a daily budget covering one check"
                    .into(),
            ));
        }
        let profile = self.store.active_profile_id().await?;
        let resolved = AgentService::new(self.store.clone())
            .resolve(&profile, &input.agent_id, &self.config)
            .await?;
        if resolved.model.transport == Transport::Acp {
            return Err(Error::Invalid(
                "Check-ins need an HTTP model: an ACP agent cannot be held read-only".into(),
            ));
        }
        sqlx::query(
            "INSERT INTO agent_instances (id, profile_id, agent_id, definition_revision, sources, \
             verify, interval_secs, per_check_micros, daily_micros, enabled, next_check) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) \
             ON CONFLICT (profile_id, id) DO UPDATE SET agent_id = excluded.agent_id, \
             definition_revision = excluded.definition_revision, sources = excluded.sources, \
             verify = excluded.verify, interval_secs = excluded.interval_secs, \
             per_check_micros = excluded.per_check_micros, daily_micros = excluded.daily_micros, \
             enabled = excluded.enabled, next_check = excluded.next_check",
        )
        .bind(&input.id)
        .bind(&profile)
        .bind(&input.agent_id)
        .bind(signed(resolved.revision)?)
        .bind(serde_json::to_string(&input.sources)?)
        .bind(serde_json::to_string(&input.verify)?)
        .bind(signed(input.interval_secs)?)
        .bind(signed(input.per_check_micros)?)
        .bind(signed(input.daily_micros)?)
        .bind(input.enabled)
        .bind(signed(now.saturating_add(input.interval_secs))?)
        .execute(self.store.writer())
        .await?;
        self.store.touch();
        self.get(&input.id).await
    }

    pub async fn get(&self, id: &str) -> Result<AgentInstance> {
        let profile = self.store.active_profile_id().await?;
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "{SELECT_INSTANCE} WHERE profile_id = ? AND id = ?"
        )))
        .bind(profile)
        .bind(id)
        .fetch_optional(self.store.reader())
        .await?
        .as_ref()
        .map(instance_row)
        .transpose()?
        .ok_or_else(|| Error::NotFound(format!("Unknown agent instance: {id}")))
    }

    pub async fn list(&self) -> Result<Vec<AgentInstance>> {
        let profile = self.store.active_profile_id().await?;
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "{SELECT_INSTANCE} WHERE profile_id = ? ORDER BY id"
        )))
        .bind(profile)
        .fetch_all(self.store.reader())
        .await?
        .iter()
        .map(instance_row)
        .collect()
    }

    pub async fn set_enabled(&self, id: &str, enabled: bool) -> Result<()> {
        let profile = self.store.active_profile_id().await?;
        let changed =
            sqlx::query("UPDATE agent_instances SET enabled = ? WHERE profile_id = ? AND id = ?")
                .bind(enabled)
                .bind(profile)
                .bind(id)
                .execute(self.store.writer())
                .await?;
        if changed.rows_affected() != 1 {
            return Err(Error::NotFound(format!("Unknown agent instance: {id}")));
        }
        self.store.touch();
        Ok(())
    }

    pub(crate) async fn definition(&self, instance: &AgentInstance) -> Result<AgentDefinition> {
        AgentService::new(self.store.clone())
            .history(&instance.profile_id, &instance.agent_id)
            .await?
            .into_iter()
            .find(|published| published.revision == instance.definition_revision)
            .map(|published| published.definition)
            .ok_or_else(|| Error::NotFound("The pinned agent revision is not available".into()))
    }
}

pub(crate) fn check_source(root: &Path, source: &str) -> Result<PathBuf> {
    let path = Path::new(source);
    let resolved = project_file(root, path)?;
    let canonical = root.canonicalize()?;
    let target = resolved.strip_prefix(&canonical).unwrap_or(&resolved);
    if is_protected(path) || is_protected(target) || target.as_os_str().is_empty() {
        return Err(Error::Invalid(format!(
            "This path cannot be a check-in source: {source}"
        )));
    }
    Ok(resolved)
}

fn instance_row(row: &SqliteRow) -> Result<AgentInstance> {
    let number = |name: &str| -> Result<u64> { Ok(row.try_get::<i64, _>(name)?.unsigned_abs()) };
    Ok(AgentInstance {
        id: row.try_get("id")?,
        profile_id: row.try_get("profile_id")?,
        agent_id: row.try_get("agent_id")?,
        definition_revision: number("definition_revision")?,
        sources: serde_json::from_str(&row.try_get::<String, _>("sources")?)?,
        verify: serde_json::from_str(&row.try_get::<String, _>("verify")?)?,
        interval_secs: number("interval_secs")?,
        per_check_micros: number("per_check_micros")?,
        daily_micros: number("daily_micros")?,
        enabled: row.try_get("enabled")?,
        next_check: number("next_check")?,
        cursor: serde_json::from_str(&row.try_get::<String, _>("cursor")?)?,
    })
}

fn signed(value: u64) -> Result<i64> {
    i64::try_from(value).map_err(|_| Error::Invalid("Number is out of range".into()))
}
