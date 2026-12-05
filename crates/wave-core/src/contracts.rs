use crate::{
    Result,
    domain::State,
    events::{EVENT_SCHEMA_VERSION, EventScope, latest_sequence},
    loops::{LoopOutcome, LoopStatus},
    runs::{Run, RunOutcome, RunService, RunStatus, UsageEntry, variant},
    sessions::{Session, SessionService},
    store::Store,
    supervision::{LeaseView, health, lease_view},
};
use serde::{Deserialize, Serialize};
use sqlx::Row;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunSummary {
    pub run: Run,
    pub session: Option<Session>,
    pub usage: Vec<UsageEntry>,
    pub lease: Option<LeaseView>,
    pub health: Option<crate::supervision::Health>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunHistory {
    pub task_id: String,
    pub runs: Vec<RunSummary>,
}

pub async fn run_history(store: &Store, task_id: &str) -> Result<RunHistory> {
    store.get(task_id).await?;
    let runs = RunService::new(store.clone());
    let sessions = SessionService::new(store.clone());
    let mut summaries = Vec::new();
    for run in runs.list(task_id).await? {
        summaries.push(RunSummary {
            session: sessions.for_run(&run.id).await?,
            usage: runs.usage(&run.id).await?,
            lease: lease_view(store, &run.id).await?,
            health: health(store, &run.id).await?,
            run,
        });
    }
    Ok(RunHistory {
        task_id: task_id.to_owned(),
        runs: summaries,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Pending,
    Active,
    Waiting,
    Finished,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Waiting {
    Approval,
    Review,
    Connection,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Health {
    Healthy,
    Quiet,
    LeaseExpired,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub phase: Phase,
    pub waiting_on: Option<Waiting>,
    pub health: Option<Health>,
    pub outcome: Option<String>,
}

impl Status {
    fn of(phase: Phase) -> Self {
        Self {
            phase,
            waiting_on: None,
            health: None,
            outcome: None,
        }
    }

    fn waiting(on: Waiting) -> Self {
        Self {
            waiting_on: Some(on),
            ..Self::of(Phase::Waiting)
        }
    }

    fn finished(outcome: &str) -> Self {
        Self {
            outcome: Some(outcome.to_owned()),
            ..Self::of(Phase::Finished)
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Links {
    pub task_id: Option<String>,
    pub run_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Projection {
    pub kind: String,
    pub id: String,
    pub status: Status,
    pub detail: Option<String>,
    pub links: Links,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionedSnapshot {
    pub schema_version: u32,
    pub cursor: u64,
    pub profile_id: String,
    pub runs: Vec<Projection>,
    pub loops: Vec<Projection>,
    pub agents: Vec<Projection>,
    pub connections: Vec<Projection>,
    pub automations: Vec<Projection>,
}

pub fn project_run_state(
    status: RunStatus,
    outcome: Option<RunOutcome>,
    task: State,
    approval_pending: bool,
    lease: Option<(i64, bool)>,
    now_millis: i64,
) -> Status {
    if status == RunStatus::Active {
        return Status {
            health: lease.map(|(expires_at, silent)| {
                if expires_at < now_millis {
                    Health::LeaseExpired
                } else if silent {
                    Health::Quiet
                } else {
                    Health::Healthy
                }
            }),
            ..Status::of(Phase::Active)
        };
    }
    match outcome {
        Some(RunOutcome::Done) => Status::finished("done"),
        Some(RunOutcome::Canceled) => Status::finished("canceled"),
        _ if task == State::NeedsYou => Status::waiting(if approval_pending {
            Waiting::Approval
        } else {
            Waiting::Review
        }),
        Some(RunOutcome::Uncertain) | None => Status::finished("uncertain"),
        Some(RunOutcome::Failed) => Status::finished("failed"),
    }
}

pub fn project_loop_state(status: LoopStatus, outcome: Option<LoopOutcome>) -> Status {
    match status {
        LoopStatus::Running => Status::of(Phase::Active),
        LoopStatus::Waiting => Status::waiting(Waiting::Review),
        LoopStatus::Finished => Status::finished(match outcome {
            Some(LoopOutcome::Done) => "done",
            Some(LoopOutcome::NoOp) => "no_op",
            Some(LoopOutcome::Blocked) => "blocked",
            Some(LoopOutcome::Failed) => "failed",
            Some(LoopOutcome::Exhausted) => "exhausted",
            Some(LoopOutcome::Stalled) => "stalled",
            Some(LoopOutcome::Canceled) => "canceled",
            None => "uncertain",
        }),
    }
}

#[derive(Clone)]
pub struct SnapshotService {
    store: Store,
}

impl SnapshotService {
    pub fn new(store: Store) -> Self {
        Self { store }
    }

    pub async fn read(&self, scope: &EventScope, now_millis: i64) -> Result<VersionedSnapshot> {
        let mut tx = self.store.reader().begin().await?;
        let cursor = latest_sequence(&mut tx).await?;
        let runs = sqlx::query(
            "SELECT r.id, r.task_id, r.status, r.outcome, \
             json_extract(t.payload, '$.state') AS state, \
             json_extract(t.payload, '$.permission_pending') AS pending, \
             json_extract(t.payload, '$.reason') AS reason, l.expires_at, h.warning \
             FROM runs r JOIN tasks t ON t.id = r.task_id \
             LEFT JOIN run_leases l ON l.run_id = r.id \
             LEFT JOIN run_health h ON h.run_id = r.id \
             WHERE r.profile_id = ? AND r.rowid = \
                 (SELECT MAX(rowid) FROM runs WHERE task_id = r.task_id) \
             ORDER BY r.rowid DESC LIMIT 100",
        )
        .bind(&scope.profile_id)
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(|row| {
            let status = project_run_state(
                variant(row.try_get("status")?)?,
                row.try_get::<Option<String>, _>("outcome")?
                    .map(variant)
                    .transpose()?,
                serde_json::from_value(serde_json::Value::String(row.try_get("state")?))?,
                row.try_get::<Option<String>, _>("pending")?.is_some(),
                row.try_get::<Option<i64>, _>("expires_at")?
                    .map(|expires_at| {
                        Ok::<_, sqlx::Error>((
                            expires_at,
                            row.try_get::<Option<String>, _>("warning")?.is_some(),
                        ))
                    })
                    .transpose()?,
                now_millis,
            );
            let id: String = row.try_get("id")?;
            Ok(Projection {
                kind: "run".into(),
                detail: row.try_get("reason")?,
                links: Links {
                    task_id: Some(row.try_get("task_id")?),
                    run_id: Some(id.clone()),
                },
                status,
                id,
            })
        })
        .collect::<Result<_>>()?;
        let loops = sqlx::query(
            "SELECT id, status, outcome, reason, task_id FROM loop_runs \
             ORDER BY rowid DESC LIMIT 100",
        )
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(|row| {
            Ok(Projection {
                kind: "loop_run".into(),
                id: row.try_get("id")?,
                status: project_loop_state(
                    variant(row.try_get("status")?)?,
                    row.try_get::<Option<String>, _>("outcome")?
                        .map(variant)
                        .transpose()?,
                ),
                detail: row.try_get("reason")?,
                links: Links {
                    task_id: row.try_get("task_id")?,
                    run_id: None,
                },
            })
        })
        .collect::<Result<_>>()?;
        let agents = sqlx::query(
            "SELECT id, revision FROM agent_active WHERE profile_id IN ('', ?) ORDER BY id",
        )
        .bind(&scope.profile_id)
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(|row| {
            Ok(Projection {
                kind: "agent".into(),
                id: row.try_get("id")?,
                status: Status::of(Phase::Pending),
                detail: Some(format!("revision {}", row.try_get::<i64, _>("revision")?)),
                links: Links::default(),
            })
        })
        .collect::<Result<_>>()?;
        let connections = sqlx::query(
            "SELECT id, status, disabled FROM connections WHERE profile_id = ? ORDER BY id",
        )
        .bind(&scope.profile_id)
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(|row| {
            let recorded: String = row.try_get("status")?;
            let disabled: bool = row.try_get("disabled")?;
            let status = if disabled {
                Status::finished("disabled")
            } else if recorded == "connected" {
                Status::of(Phase::Active)
            } else {
                Status::waiting(Waiting::Connection)
            };
            Ok(Projection {
                kind: "connection".into(),
                id: row.try_get("id")?,
                status,
                detail: Some(format!("last recorded: {recorded}")),
                links: Links::default(),
            })
        })
        .collect::<Result<_>>()?;
        let automations = sqlx::query(
            "SELECT id, definition_id, status, error, target_kind, target_id \
             FROM automation_firings ORDER BY rowid DESC LIMIT 100",
        )
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(|row| {
            let status = match row.try_get::<String, _>("status")?.as_str() {
                "failed" => Status::finished("failed"),
                "dispatched" => Status::finished("dispatched"),
                _ => Status::of(Phase::Pending),
            };
            let is_task = row.try_get::<String, _>("target_kind")? == "task";
            Ok(Projection {
                kind: "firing".into(),
                id: row.try_get("id")?,
                status,
                detail: row
                    .try_get::<Option<String>, _>("error")?
                    .or(Some(row.try_get("definition_id")?)),
                links: Links {
                    task_id: row
                        .try_get::<Option<String>, _>("target_id")?
                        .filter(|_| is_task),
                    run_id: None,
                },
            })
        })
        .collect::<Result<_>>()?;
        Ok(VersionedSnapshot {
            schema_version: EVENT_SCHEMA_VERSION,
            cursor,
            profile_id: scope.profile_id.clone(),
            runs,
            loops,
            agents,
            connections,
            automations,
        })
    }
}
