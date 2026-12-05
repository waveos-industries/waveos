use crate::{
    Error, Result,
    agents::{AgentService, ResolvedAgent},
    config::{Config, Transport},
    context::compact,
    domain::{State, Task},
    redaction::Redactor,
    runs::{Run, RunService, RunStatus, variant},
    sessions::{ContinuationMode, SessionService},
    store::{Store, validate_id},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::path::PathBuf;

const MAX_CONTEXT_BYTES: usize = 18_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HandoffStatus {
    Prepared,
    Confirmed,
    Delivered,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HandoffPreview {
    pub id: String,
    pub digest: String,
    pub source_session_id: String,
    pub task_id: String,
    pub target_agent_id: String,
    pub target_agent_revision: u64,
    pub context: String,
    pub native_resume: bool,
    pub unresolved_approvals: Vec<String>,
    pub remaining_micros: u64,
    pub remaining_tokens: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Handoff {
    pub id: String,
    pub source_session_id: String,
    pub task_id: String,
    pub target_agent_id: String,
    pub target_agent_revision: u64,
    pub digest: String,
    pub status: HandoffStatus,
    pub target_session_id: Option<String>,
    pub created_at: String,
}

#[derive(Clone)]
pub struct HandoffService {
    root: PathBuf,
    config: Config,
    store: Store,
}

impl HandoffService {
    pub fn new(root: PathBuf, config: Config, store: Store) -> Self {
        Self {
            root,
            config,
            store,
        }
    }

    pub async fn prepare(&self, session_id: &str, target_agent_id: &str) -> Result<HandoffPreview> {
        validate_id(session_id)?;
        validate_id(target_agent_id)?;
        let mut preview = self.preview(session_id, target_agent_id).await?;
        preview.id = sqlx::query_scalar(
            "INSERT INTO handoffs (id, source_session_id, task_id, target_agent_id, \
             target_agent_revision, context, context_digest, status) \
             VALUES ('HAND-' || lower(hex(randomblob(16))), ?, ?, ?, ?, ?, ?, 'prepared') \
             ON CONFLICT (context_digest) DO UPDATE SET context = excluded.context RETURNING id",
        )
        .bind(&preview.source_session_id)
        .bind(&preview.task_id)
        .bind(&preview.target_agent_id)
        .bind(i64::try_from(preview.target_agent_revision).unwrap_or(i64::MAX))
        .bind(&preview.context)
        .bind(&preview.digest)
        .fetch_one(self.store.writer())
        .await?;
        self.store.touch();
        Ok(preview)
    }

    async fn preview(&self, session_id: &str, target_agent_id: &str) -> Result<HandoffPreview> {
        let sessions = SessionService::new(self.store.clone());
        let session = sessions.get(session_id).await?;
        let runs = RunService::new(self.store.clone());
        let run = runs.get(&session.run_id).await?;
        if run.status == RunStatus::Active {
            return Err(Error::Conflict(
                "Wait for the source run to finish before handing off".into(),
            ));
        }
        let task = self.store.get(&run.task_id).await?;
        if !matches!(task.state, State::Planned | State::NeedsYou) {
            return Err(Error::Conflict(
                "Only Planned or NeedsYou tasks can be handed off".into(),
            ));
        }
        if runs
            .list(&task.id)
            .await?
            .last()
            .is_some_and(|latest| latest.id != run.id)
        {
            return Err(Error::Conflict(
                "Hand off from the latest session of this task".into(),
            ));
        }
        let profile = self.store.active_profile_id().await?;
        let target = AgentService::new(self.store.clone())
            .resolve(&profile, target_agent_id, &self.config)
            .await?;
        if target.model.transport == Transport::Acp && self.config.policy.strict_budget {
            return Err(Error::Invalid(
                "The target agent uses ACP, which strict_budget does not allow".into(),
            ));
        }
        refuse_widening(&run, &task, &target)?;
        let transcript = sessions
            .continuation(session_id, ContinuationMode::Replay)
            .await?
            .transcript
            .unwrap_or_default();
        let unresolved: Vec<String> = task.permission_pending.iter().cloned().collect();
        let redactor = Redactor::for_config(&self.config, &self.store).await?;
        let context = redactor.redact(&compact(
            &format!(
                "Handoff for task {task_id} from session {session_id} (run {run_id}).\n\
                 Native resume is not available; this is a replay in a new conversation.\n\
                 Workspace: {workspace}\n\
                 Last stop reason: {reason}\n\
                 Unresolved tool approvals, not granted to you: {approvals}\n\n{transcript}",
                task_id = task.id,
                run_id = run.id,
                workspace = run.workspace.as_deref().unwrap_or("unknown"),
                reason = task.reason.as_deref().unwrap_or("none"),
                approvals = unresolved.len(),
            ),
            MAX_CONTEXT_BYTES,
        ));
        let digest = format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&(
                session_id,
                &target.agent_id,
                target.revision,
                &context,
                &task,
            ))?)
        );
        Ok(HandoffPreview {
            id: String::new(),
            digest,
            source_session_id: session_id.to_owned(),
            remaining_micros: task.cost_ceiling_micros.saturating_sub(task.spent_micros),
            remaining_tokens: task.token_budget.saturating_sub(task.used_tokens),
            task_id: task.id,
            target_agent_id: target.agent_id,
            target_agent_revision: target.revision,
            context,
            native_resume: false,
            unresolved_approvals: unresolved,
        })
    }

    pub async fn confirm(&self, preview_digest: &str) -> Result<Handoff> {
        let record = self
            .find("context_digest", preview_digest)
            .await?
            .ok_or_else(|| Error::NotFound("Unknown handoff preview".into()))?;
        if record.status != HandoffStatus::Prepared {
            return Ok(record);
        }
        let current = self
            .preview(&record.source_session_id, &record.target_agent_id)
            .await?;
        if current.digest != record.digest {
            return Err(Error::Conflict(
                "The task or target agent changed; prepare the handoff again".into(),
            ));
        }
        let _lock = crate::workspace::Lock::acquire(
            &self
                .root
                .join(format!(".waveos/locks/task-{}.lock", record.task_id)),
        )?;
        let mut tx = self.store.begin().await?;
        let previous: String = sqlx::query_scalar("SELECT payload FROM tasks WHERE id = ?")
            .bind(&record.task_id)
            .fetch_one(&mut *tx)
            .await?;
        let mut task: Task = serde_json::from_str(&previous)?;
        task.agent = Some(record.target_agent_id.clone());
        task.approved_tools.clear();
        task.permission_pending = None;
        sqlx::query("UPDATE tasks SET payload = ? WHERE id = ?")
            .bind(serde_json::to_string(&task)?)
            .bind(&record.task_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE handoffs SET status = 'confirmed' WHERE id = ?")
            .bind(&record.id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        self.store.touch();
        self.get(&record.id).await
    }

    pub async fn get(&self, id: &str) -> Result<Handoff> {
        self.find("id", id)
            .await?
            .ok_or_else(|| Error::NotFound(format!("Unknown handoff: {id}")))
    }

    async fn find(&self, column: &str, value: &str) -> Result<Option<Handoff>> {
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT id, source_session_id, task_id, target_agent_id, target_agent_revision, \
             context_digest, status, target_session_id, created_at FROM handoffs WHERE {column} = ?"
        )))
        .bind(value)
        .fetch_optional(self.store.reader())
        .await?;
        row.map(|row| {
            Ok(Handoff {
                id: row.try_get("id")?,
                source_session_id: row.try_get("source_session_id")?,
                task_id: row.try_get("task_id")?,
                target_agent_id: row.try_get("target_agent_id")?,
                target_agent_revision: row
                    .try_get::<i64, _>("target_agent_revision")?
                    .unsigned_abs(),
                digest: row.try_get("context_digest")?,
                status: variant(row.try_get("status")?)?,
                target_session_id: row.try_get("target_session_id")?,
                created_at: row.try_get("created_at")?,
            })
        })
        .transpose()
    }

    pub async fn deliver(&self, task_id: &str, session_id: &str) -> Result<Option<String>> {
        deliver(&self.store, task_id, session_id).await
    }
}

pub(crate) async fn deliver(
    store: &Store,
    task_id: &str,
    session_id: &str,
) -> Result<Option<String>> {
    let mut tx = store.begin().await?;
    sqlx::query(
        "UPDATE handoffs SET status = 'delivered', target_session_id = ? WHERE id = \
         (SELECT id FROM handoffs WHERE task_id = ? AND status = 'confirmed' \
          ORDER BY rowid DESC LIMIT 1)",
    )
    .bind(session_id)
    .bind(task_id)
    .execute(&mut *tx)
    .await?;
    let context = sqlx::query_scalar(
        "SELECT context FROM handoffs WHERE task_id = ? AND target_session_id = ? \
         ORDER BY rowid DESC LIMIT 1",
    )
    .bind(task_id)
    .bind(session_id)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(context)
}

fn refuse_widening(run: &Run, task: &Task, target: &ResolvedAgent) -> Result<()> {
    let Some(source) = run
        .config_snapshot
        .as_ref()
        .and_then(|snapshot| snapshot.get("agent"))
        .filter(|agent| !agent.is_null())
    else {
        return Ok(());
    };
    let list = |pointer: &str| -> Option<Vec<String>> {
        source
            .pointer(pointer)
            .and_then(|value| serde_json::from_value(value.clone()).ok())
    };
    let within = |allowed: &Option<Vec<String>>, requested: &Option<Vec<String>>| {
        allowed.as_ref().is_none_or(|allowed| {
            requested
                .as_ref()
                .is_some_and(|requested| requested.iter().all(|item| allowed.contains(item)))
        })
    };
    let connections = list("/connections").unwrap_or_default();
    let connections_within = target
        .connections
        .iter()
        .flatten()
        .all(|item| connections.contains(item));
    if !within(&list("/policy/allowed_tools"), &target.policy.allowed_tools)
        || !within(&list("/mcp_servers"), &target.mcp_servers)
        || !connections_within
    {
        return Err(Error::Invalid(format!(
            "Handing task {} to {} would widen its tools, servers or connections",
            task.id, target.agent_id
        )));
    }
    Ok(())
}
