use crate::{
    Error, Result,
    budget::{self, UsageLimit},
    config::{Config, Transport},
    domain::{State, Task, WorkspaceMode},
    runs::{RunOutcome, RunService, RunStatus},
    store::{Store, validate_id},
    workspace::{Lock, Workspace},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{Row, SqliteConnection};
use std::path::{Path, PathBuf};

pub const MAX_ACTIVE_CHILDREN: i64 = 3;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChildRequest {
    pub request_id: String,
    pub title: String,
    pub prompt: String,
    pub verify: Vec<String>,
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default)]
    pub mode: Option<WorkspaceMode>,
    pub cost_micros: u64,
    pub tokens: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChildRelation {
    pub task_id: String,
    pub parent_task_id: String,
    pub parent_run_id: String,
    pub run_id: Option<String>,
    pub request_id: String,
    pub ordinal: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChildStatus {
    pub task_id: String,
    pub run_id: Option<String>,
    pub title: String,
    pub state: State,
    pub completed: bool,
    pub held_micros: u64,
    pub spent_micros: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChildNotification {
    pub child_task_id: String,
    pub outcome: RunOutcome,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChildSummary {
    pub parent_run_id: String,
    pub parent_task_id: String,
    pub pending: usize,
    pub children: Vec<ChildStatus>,
    pub notifications: Vec<ChildNotification>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChildLink {
    pub parent_task_id: String,
    pub child_task_id: String,
}

#[derive(Clone)]
pub struct DelegationService {
    root: PathBuf,
    store: Store,
}

impl DelegationService {
    pub fn new(root: PathBuf, store: Store) -> Self {
        Self { root, store }
    }

    pub async fn spawn(&self, parent_run_id: &str, request: ChildRequest) -> Result<ChildRelation> {
        validate_id(parent_run_id)?;
        validate_id(&request.request_id)?;
        validate_request(&request)?;
        if let Some(agent) = &request.agent {
            self.check_agent(agent).await?;
        }
        let parent_run = RunService::new(self.store.clone())
            .get(parent_run_id)
            .await?;
        let parent_id = parent_run.task_id.clone();
        self.reconcile(&parent_id).await?;
        let digest = format!("{:x}", Sha256::digest(serde_json::to_vec(&request)?));
        let mut tx = self.store.begin().await?;
        let existing = sqlx::query(
            "SELECT child_task_id, parent_task_id, parent_run_id, child_run_id, request_id, \
             ordinal, digest FROM run_relations WHERE parent_run_id = ? AND request_id = ?",
        )
        .bind(parent_run_id)
        .bind(&request.request_id)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(row) = existing {
            if row.try_get::<String, _>("digest")? != digest {
                return Err(Error::Conflict(
                    "This request ID was already used for a different child".into(),
                ));
            }
            return relation_row(&row);
        }
        let parent = task_on(&mut tx, &parent_id).await?;
        if matches!(parent.state, State::Done | State::Canceled) {
            return Err(Error::Conflict(
                "The parent task is already finished".into(),
            ));
        }
        let latest: String =
            sqlx::query_scalar("SELECT id FROM runs WHERE task_id = ? ORDER BY rowid DESC LIMIT 1")
                .bind(&parent_id)
                .fetch_one(&mut *tx)
                .await?;
        if latest != parent_run_id {
            return Err(Error::Conflict(
                "Delegate from the latest run of the parent task".into(),
            ));
        }
        refuse_fenced(&mut tx, &parent_id).await?;
        let nested: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM run_relations WHERE child_task_id = ?)",
        )
        .bind(&parent_id)
        .fetch_one(&mut *tx)
        .await?;
        if nested {
            return Err(Error::Invalid(
                "Delegation depth is limited to one level".into(),
            ));
        }
        let totals = sqlx::query(
            "SELECT COUNT(*) AS total, \
             COALESCE(SUM(completed_at IS NULL), 0) AS active, \
             COALESCE(SUM(COALESCE(actual_cost, held_cost)), 0) AS cost, \
             COALESCE(SUM(COALESCE(actual_tokens, held_tokens)), 0) AS tokens \
             FROM run_relations WHERE parent_task_id = ?",
        )
        .bind(&parent_id)
        .fetch_one(&mut *tx)
        .await?;
        if totals.try_get::<i64, _>("active")? >= MAX_ACTIVE_CHILDREN {
            return Err(Error::Conflict(format!(
                "A parent can have at most {MAX_ACTIVE_CHILDREN} active children"
            )));
        }
        let reserved = sqlx::query("SELECT reserved_cost, reserved_tokens FROM tasks WHERE id = ?")
            .bind(&parent_id)
            .fetch_one(&mut *tx)
            .await?;
        let cost_left = parent
            .cost_ceiling_micros
            .saturating_sub(parent.spent_micros)
            .saturating_sub(reserved.try_get::<i64, _>("reserved_cost")?.unsigned_abs())
            .saturating_sub(totals.try_get::<i64, _>("cost")?.unsigned_abs());
        let tokens_left = parent
            .token_budget
            .saturating_sub(parent.used_tokens)
            .saturating_sub(
                reserved
                    .try_get::<i64, _>("reserved_tokens")?
                    .unsigned_abs(),
            )
            .saturating_sub(totals.try_get::<i64, _>("tokens")?.unsigned_abs());
        if request.cost_micros > cost_left || request.tokens > tokens_left {
            return Err(Error::Invalid(
                "The parent task does not have enough remaining budget for this child".into(),
            ));
        }
        let ordinal = totals.try_get::<i64, _>("total")? + 1;
        let child_id: String = sqlx::query_scalar("SELECT 'CHILD-' || lower(hex(randomblob(16)))")
            .fetch_one(&mut *tx)
            .await?;
        let mut child = Task::new(
            child_id.clone(),
            request.title.clone(),
            request.cost_micros,
            request.tokens,
        );
        child.prompt = request.prompt.clone();
        child.verify = request.verify.clone();
        child.agent = request.agent.clone().or_else(|| parent.agent.clone());
        child.tier = parent.tier;
        child.mode = Some(WorkspaceMode::Worktree);
        child.require_red = Some(false);
        sqlx::query("INSERT INTO tasks (id, payload) VALUES (?, ?)")
            .bind(&child_id)
            .bind(serde_json::to_string(&child)?)
            .execute(&mut *tx)
            .await?;
        budget::reserve_for_holder(
            &mut tx,
            &parent_id,
            &holder(&child_id),
            UsageLimit {
                cost_micros: request.cost_micros,
                tokens: request.tokens,
            },
        )
        .await?;
        sqlx::query(
            "INSERT INTO run_relations (child_task_id, parent_task_id, parent_run_id, request_id, \
             kind, ordinal, digest, held_cost, held_tokens) \
             VALUES (?, ?, ?, ?, 'delegation', ?, ?, ?, ?)",
        )
        .bind(&child_id)
        .bind(&parent_id)
        .bind(parent_run_id)
        .bind(&request.request_id)
        .bind(ordinal)
        .bind(&digest)
        .bind(signed(request.cost_micros)?)
        .bind(signed(request.tokens)?)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        self.store.touch();
        Ok(ChildRelation {
            task_id: child_id,
            parent_task_id: parent_id,
            parent_run_id: parent_run_id.to_owned(),
            run_id: None,
            request_id: request.request_id,
            ordinal: u32::try_from(ordinal).unwrap_or(u32::MAX),
        })
    }

    async fn check_agent(&self, agent: &str) -> Result<()> {
        let config = Config::load(&self.root)?;
        let profile = self.store.active_profile_id().await?;
        let resolved = crate::agents::AgentService::new(self.store.clone())
            .resolve(&profile, agent, &config)
            .await?;
        if resolved.model.transport == Transport::Acp && config.policy.strict_budget {
            return Err(Error::Invalid(
                "An ACP child cannot run while policy.strict_budget is enabled".into(),
            ));
        }
        Ok(())
    }

    async fn reconcile(&self, parent_task_id: &str) -> Result<()> {
        let finished: Vec<String> = sqlx::query_scalar(
            "SELECT r.child_task_id FROM run_relations r JOIN tasks t ON t.id = r.child_task_id \
             WHERE r.parent_task_id = ? AND r.completed_at IS NULL \
             AND json_extract(t.payload, '$.state') IN ('Done', 'Canceled') \
             AND NOT EXISTS(SELECT 1 FROM runs WHERE task_id = t.id AND status = 'active')",
        )
        .bind(parent_task_id)
        .fetch_all(self.store.reader())
        .await?;
        for child_id in finished {
            let mut tx = self.store.begin().await?;
            let child = task_on(&mut tx, &child_id).await?;
            let outcome = match child.state {
                State::Done => "done",
                State::Canceled => "canceled",
                _ => continue,
            };
            let changed = sqlx::query(
                "UPDATE run_relations SET completed_at = CURRENT_TIMESTAMP, actual_cost = ?, \
                 actual_tokens = ?, child_run_id = \
                 (SELECT id FROM runs WHERE task_id = ? ORDER BY rowid DESC LIMIT 1) \
                 WHERE child_task_id = ? AND completed_at IS NULL",
            )
            .bind(signed(child.spent_micros)?)
            .bind(signed(child.used_tokens)?)
            .bind(&child_id)
            .bind(&child_id)
            .execute(&mut *tx)
            .await?;
            if changed.rows_affected() == 1 {
                sqlx::query(
                    "INSERT OR IGNORE INTO child_notifications \
                     (child_task_id, parent_task_id, outcome) VALUES (?, ?, ?)",
                )
                .bind(&child_id)
                .bind(parent_task_id)
                .bind(outcome)
                .execute(&mut *tx)
                .await?;
                budget::settle_for_task(
                    &mut tx,
                    &holder(&child_id),
                    Some((signed(child.spent_micros)?, signed(child.used_tokens)?)),
                )
                .await?;
            }
            tx.commit().await?;
            self.store.touch();
        }
        Ok(())
    }

    pub async fn join(&self, parent_run_id: &str) -> Result<ChildSummary> {
        validate_id(parent_run_id)?;
        let parent = RunService::new(self.store.clone())
            .get(parent_run_id)
            .await?;
        self.reconcile(&parent.task_id).await?;
        let runs = RunService::new(self.store.clone());
        let rows = sqlx::query(
            "SELECT child_task_id, completed_at IS NOT NULL AS completed, held_cost \
             FROM run_relations WHERE parent_task_id = ? ORDER BY ordinal",
        )
        .bind(&parent.task_id)
        .fetch_all(self.store.reader())
        .await?;
        let mut children = Vec::with_capacity(rows.len());
        for row in rows {
            let task_id: String = row.try_get("child_task_id")?;
            let task = self.store.get(&task_id).await?;
            let run_id = runs
                .list(&task_id)
                .await?
                .into_iter()
                .next_back()
                .map(|run| run.id);
            children.push(ChildStatus {
                run_id,
                title: task.title,
                state: task.state,
                completed: row.try_get("completed")?,
                held_micros: row.try_get::<i64, _>("held_cost")?.unsigned_abs(),
                spent_micros: task.spent_micros,
                task_id,
            });
        }
        let notifications = sqlx::query(
            "SELECT child_task_id, outcome, created_at FROM child_notifications \
             WHERE parent_task_id = ? ORDER BY rowid",
        )
        .bind(&parent.task_id)
        .fetch_all(self.store.reader())
        .await?
        .into_iter()
        .map(|row| {
            Ok(ChildNotification {
                child_task_id: row.try_get("child_task_id")?,
                outcome: crate::runs::variant(row.try_get("outcome")?)?,
                created_at: row.try_get("created_at")?,
            })
        })
        .collect::<Result<_>>()?;
        Ok(ChildSummary {
            parent_run_id: parent_run_id.to_owned(),
            parent_task_id: parent.task_id,
            pending: children.iter().filter(|child| !child.completed).count(),
            children,
            notifications,
        })
    }

    pub async fn links(&self) -> Result<Vec<ChildLink>> {
        sqlx::query(
            "SELECT parent_task_id, child_task_id FROM run_relations \
             ORDER BY parent_task_id, ordinal",
        )
        .fetch_all(self.store.reader())
        .await?
        .iter()
        .map(|row| {
            Ok(ChildLink {
                parent_task_id: row.try_get("parent_task_id")?,
                child_task_id: row.try_get("child_task_id")?,
            })
        })
        .collect()
    }

    pub async fn cancel(&self, parent_run_id: &str) -> Result<ChildSummary> {
        validate_id(parent_run_id)?;
        let parent = RunService::new(self.store.clone())
            .get(parent_run_id)
            .await?;
        self.cancel_children(&parent.task_id).await?;
        self.join(parent_run_id).await
    }

    async fn cancel_children(&self, parent_task_id: &str) -> Result<()> {
        let mut tx = self.store.begin().await?;
        sqlx::query("INSERT OR IGNORE INTO delegation_fences (parent_task_id) VALUES (?)")
            .bind(parent_task_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        let pending: Vec<String> = sqlx::query_scalar(
            "SELECT child_task_id FROM run_relations \
             WHERE parent_task_id = ? AND completed_at IS NULL",
        )
        .bind(parent_task_id)
        .fetch_all(self.store.reader())
        .await?;
        for child in pending {
            let state = self.store.get(&child).await?.state;
            if !matches!(state, State::Done | State::Canceled) {
                stop_task(&self.root, &self.store, &child).await?;
            }
        }
        self.reconcile(parent_task_id).await
    }

    pub async fn require_integrated(
        &self,
        parent_task_id: &str,
        workspace: &Workspace,
    ) -> Result<()> {
        let children: Vec<String> = sqlx::query_scalar(
            "SELECT child_task_id FROM run_relations WHERE parent_task_id = ? ORDER BY ordinal",
        )
        .bind(parent_task_id)
        .fetch_all(self.store.reader())
        .await?;
        for id in children {
            let child = self.store.get(&id).await?;
            match child.state {
                State::Canceled => continue,
                State::Done => {}
                state => {
                    return Err(Error::Invalid(format!(
                        "Child task {id} is still {state:?}"
                    )));
                }
            }
            let path = child.workspace.as_deref().ok_or_else(|| {
                Error::Invalid(format!("Child task {id} has no verified workspace"))
            })?;
            workspace
                .ensure_dependency_integrated(Path::new(path))
                .await
                .map_err(|error| Error::Invalid(format!("Child task {id}: {error}")))?;
        }
        Ok(())
    }

    pub async fn refuse_orphan(&self, task_id: &str) -> Result<()> {
        let parent: Option<String> =
            sqlx::query_scalar("SELECT parent_task_id FROM run_relations WHERE child_task_id = ?")
                .bind(task_id)
                .fetch_optional(self.store.reader())
                .await?;
        if let Some(parent) = parent {
            let mut connection = self.store.reader().acquire().await?;
            refuse_fenced(&mut connection, &parent).await?;
        }
        Ok(())
    }
}

pub async fn cancel_task(root: &Path, store: &Store, id: &str) -> Result<()> {
    validate_id(id)?;
    stop_task(root, store, id).await?;
    let delegated: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM run_relations WHERE parent_task_id = ?)")
            .bind(id)
            .fetch_one(store.reader())
            .await?;
    if delegated {
        DelegationService::new(root.to_owned(), store.clone())
            .cancel_children(id)
            .await?;
    }
    Ok(())
}

async fn stop_task(root: &Path, store: &Store, id: &str) -> Result<()> {
    let task = store.get(id).await?;
    let running = RunService::new(store.clone())
        .list(id)
        .await?
        .iter()
        .any(|run| run.status == RunStatus::Active);
    if task.state.active() || (running && task.state == State::Planned) {
        store.request_cancel(id);
        tokio::fs::create_dir_all(root.join(".waveos/cancel")).await?;
        tokio::fs::write(root.join(".waveos/cancel").join(id), b"cancel").await?;
    } else if matches!(task.state, State::Planned | State::NeedsYou) {
        let _lock = Lock::acquire(&root.join(format!(".waveos/locks/task-{id}.lock")))?;
        store
            .transition(id, State::Canceled, Some("Canceled by user".into()))
            .await?;
    } else {
        return Err(Error::Invalid("Task is already terminal".into()));
    }
    Ok(())
}

pub(crate) async fn refuse_unfinished_children(
    connection: &mut SqliteConnection,
    task_id: &str,
) -> Result<()> {
    let unfinished: Vec<String> = sqlx::query_scalar(
        "SELECT r.child_task_id FROM run_relations r JOIN tasks t ON t.id = r.child_task_id \
         WHERE r.parent_task_id = ? \
         AND json_extract(t.payload, '$.state') NOT IN ('Done', 'Canceled') ORDER BY r.ordinal",
    )
    .bind(task_id)
    .fetch_all(connection)
    .await?;
    if unfinished.is_empty() {
        Ok(())
    } else {
        Err(Error::Conflict(format!(
            "Delegated children are not finished: {}",
            unfinished.join(", ")
        )))
    }
}

async fn refuse_fenced(connection: &mut SqliteConnection, parent_task_id: &str) -> Result<()> {
    let fenced: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM delegation_fences WHERE parent_task_id = ?1) \
         OR EXISTS(SELECT 1 FROM tasks WHERE id = ?1 \
             AND json_extract(payload, '$.state') = 'Canceled')",
    )
    .bind(parent_task_id)
    .fetch_one(connection)
    .await?;
    if fenced {
        Err(Error::Conflict(
            "Delegation was canceled for this parent".into(),
        ))
    } else {
        Ok(())
    }
}

async fn task_on(connection: &mut SqliteConnection, id: &str) -> Result<Task> {
    let payload: String = sqlx::query_scalar("SELECT payload FROM tasks WHERE id = ?")
        .bind(id)
        .fetch_optional(connection)
        .await?
        .ok_or_else(|| Error::NotFound(format!("Unknown task: {id}")))?;
    Ok(serde_json::from_str(&payload)?)
}

fn validate_request(request: &ChildRequest) -> Result<()> {
    if request.mode == Some(WorkspaceMode::Branch) {
        return Err(Error::Invalid(
            "A child writes in its own worktree; branch mode would share the parent checkout"
                .into(),
        ));
    }
    if request.title.trim().is_empty()
        || request.prompt.trim().is_empty()
        || request
            .verify
            .first()
            .is_none_or(|program| program.trim().is_empty())
        || request.tokens == 0
    {
        return Err(Error::Invalid(
            "A child needs a title, prompt, verification argv and a token limit".into(),
        ));
    }
    Ok(())
}

fn holder(child_task_id: &str) -> String {
    format!("child:{child_task_id}")
}

fn relation_row(row: &sqlx::sqlite::SqliteRow) -> Result<ChildRelation> {
    Ok(ChildRelation {
        task_id: row.try_get("child_task_id")?,
        parent_task_id: row.try_get("parent_task_id")?,
        parent_run_id: row.try_get("parent_run_id")?,
        run_id: row.try_get("child_run_id")?,
        request_id: row.try_get("request_id")?,
        ordinal: row.try_get("ordinal")?,
    })
}

fn signed(value: u64) -> Result<i64> {
    i64::try_from(value).map_err(|_| Error::Invalid("Budget overflow".into()))
}
