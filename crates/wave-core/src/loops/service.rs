use super::definition::{LoopDefinition, LoopRevision};
use crate::{
    Error, Result,
    agents::AgentService,
    budget::{Balance, BudgetService, UsageLimit, open_on},
    config::Config,
    runs::variant,
    store::{Store, validate_id},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{Row, SqliteConnection, sqlite::SqliteRow};
use std::path::PathBuf;

const SELECT_RUN: &str = "SELECT id, definition_id, request_id, definition_snapshot, status, phase, \
     outcome, iteration, attempt, failures, revision, budget_account_id, task_id, findings, reason, \
     created_at, finished_at FROM loop_runs";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoopStatus {
    Running,
    Waiting,
    Finished,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoopPhase {
    Baseline,
    Implement,
    Review,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoopOutcome {
    Done,
    NoOp,
    Blocked,
    Failed,
    Exhausted,
    Stalled,
    Canceled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepKind {
    Implement,
    Verify,
    Review,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    Running,
    Completed,
    Failed,
    Uncertain,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewAction {
    Approve,
    Revise,
    Reject,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewDecision {
    pub action: ReviewAction,
    pub actor: String,
    #[serde(default)]
    pub findings: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoopRun {
    pub id: String,
    pub definition_id: String,
    pub request_id: String,
    pub definition: LoopDefinition,
    pub status: LoopStatus,
    pub phase: LoopPhase,
    pub outcome: Option<LoopOutcome>,
    pub iteration: u32,
    pub attempt: u32,
    pub failures: u32,
    pub revision: u64,
    pub budget_account_id: String,
    pub task_id: Option<String>,
    pub findings: String,
    pub reason: Option<String>,
    pub created_at: String,
    pub finished_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoopStep {
    pub id: String,
    pub iteration: u32,
    pub attempt: u32,
    pub kind: StepKind,
    pub status: StepStatus,
    pub task_id: Option<String>,
    pub child_run_id: Option<String>,
    pub fingerprint: Option<String>,
    pub findings_digest: Option<String>,
    pub detail: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoopDetail {
    pub run: LoopRun,
    pub steps: Vec<LoopStep>,
    pub balance: Balance,
}

#[derive(Clone)]
pub struct LoopService {
    pub(super) root: PathBuf,
    pub(super) config: Config,
    pub(super) store: Store,
}

impl LoopService {
    pub fn new(root: PathBuf, config: Config, store: Store) -> Self {
        Self {
            root,
            config,
            store,
        }
    }

    pub(super) async fn check_references(&self, definition: &LoopDefinition) -> Result<()> {
        definition.validate(&self.root)?;
        let profile = self.store.active_profile_id().await?;
        let agents = AgentService::new(self.store.clone());
        for agent in [&definition.agent, &definition.reviewer]
            .into_iter()
            .flatten()
        {
            agents.resolve(&profile, agent, &self.config).await?;
        }
        Ok(())
    }

    pub async fn publish(&self, definition: LoopDefinition) -> Result<LoopRevision> {
        self.check_references(&definition).await?;
        let mut tx = self.store.begin().await?;
        publish_on(&mut tx, &definition).await?;
        tx.commit().await?;
        self.store.touch();
        self.definition(&definition.id).await
    }

    pub async fn definition(&self, id: &str) -> Result<LoopRevision> {
        sqlx::query(
            "SELECT revision, digest, payload, created_at FROM loop_definitions \
             WHERE id = ? AND id NOT IN (SELECT id FROM loop_retired) \
             ORDER BY revision DESC LIMIT 1",
        )
        .bind(id)
        .fetch_optional(self.store.reader())
        .await?
        .as_ref()
        .map(revision_row)
        .transpose()?
        .ok_or_else(|| Error::NotFound(format!("Unknown Loop: {id}")))
    }

    pub async fn definitions(&self) -> Result<Vec<LoopRevision>> {
        sqlx::query(
            "SELECT revision, digest, payload, created_at FROM loop_definitions d \
             WHERE revision = (SELECT MAX(revision) FROM loop_definitions WHERE id = d.id) \
             AND id NOT IN (SELECT id FROM loop_retired) \
             ORDER BY id",
        )
        .fetch_all(self.store.reader())
        .await?
        .iter()
        .map(revision_row)
        .collect()
    }

    pub async fn start(&self, definition_id: &str, request_id: &str) -> Result<LoopRun> {
        validate_id(request_id).map_err(|_| {
            Error::Invalid(
                "Request ID must contain only letters, numbers, hyphens or underscores".into(),
            )
        })?;
        if let Some(existing) = self.find(definition_id, request_id).await? {
            return Ok(existing);
        }
        let current = self.definition(definition_id).await?;
        self.check_references(&current.definition).await?;
        let mut tx = self.store.begin().await?;
        let existing: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM loop_runs WHERE definition_id = ? AND request_id = ?)",
        )
        .bind(definition_id)
        .bind(request_id)
        .fetch_one(&mut *tx)
        .await?;
        if !existing {
            let account = open_on(
                &mut tx,
                UsageLimit {
                    cost_micros: current.definition.cost_ceiling_micros,
                    tokens: current.definition.token_budget,
                },
            )
            .await?;
            sqlx::query(
                "INSERT INTO loop_runs (id, definition_id, request_id, definition_snapshot, \
                 status, phase, budget_account_id) \
                 VALUES ('LOOP-' || lower(hex(randomblob(16))), ?, ?, ?, 'running', 'baseline', ?)",
            )
            .bind(definition_id)
            .bind(request_id)
            .bind(serde_json::to_string(&current.definition)?)
            .bind(account)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        self.store.touch();
        self.find(definition_id, request_id)
            .await?
            .ok_or_else(|| Error::NotFound("Loop run disappeared".into()))
    }

    async fn find(&self, definition_id: &str, request_id: &str) -> Result<Option<LoopRun>> {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "{SELECT_RUN} WHERE definition_id = ? AND request_id = ?"
        )))
        .bind(definition_id)
        .bind(request_id)
        .fetch_optional(self.store.reader())
        .await?
        .as_ref()
        .map(run_row)
        .transpose()
    }

    pub async fn get(&self, run_id: &str) -> Result<LoopRun> {
        sqlx::query(sqlx::AssertSqlSafe(format!("{SELECT_RUN} WHERE id = ?")))
            .bind(run_id)
            .fetch_optional(self.store.reader())
            .await?
            .as_ref()
            .map(run_row)
            .transpose()?
            .ok_or_else(|| Error::NotFound(format!("Unknown Loop run: {run_id}")))
    }

    pub async fn list(&self) -> Result<Vec<LoopRun>> {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "{SELECT_RUN} ORDER BY rowid DESC LIMIT 100"
        )))
        .fetch_all(self.store.reader())
        .await?
        .iter()
        .map(run_row)
        .collect()
    }

    pub async fn balance(&self, run_id: &str) -> Result<Balance> {
        let run = self.get(run_id).await?;
        BudgetService::new(self.store.clone())
            .balance(&run.budget_account_id)
            .await
    }

    pub async fn detail(&self, run_id: &str) -> Result<LoopDetail> {
        Ok(LoopDetail {
            run: self.get(run_id).await?,
            steps: self.steps(run_id).await?,
            balance: self.balance(run_id).await?,
        })
    }

    pub async fn steps(&self, run_id: &str) -> Result<Vec<LoopStep>> {
        sqlx::query(
            "SELECT id, iteration, attempt, kind, status, task_id, child_run_id, fingerprint, \
             findings_digest, detail, created_at FROM loop_steps WHERE loop_run_id = ? \
             ORDER BY rowid",
        )
        .bind(run_id)
        .fetch_all(self.store.reader())
        .await?
        .iter()
        .map(step_row)
        .collect()
    }

    pub(super) async fn update(&self, run: &LoopRun) -> Result<LoopRun> {
        let status = match run.status {
            LoopStatus::Running => "running",
            LoopStatus::Waiting => "waiting",
            LoopStatus::Finished => "finished",
        };
        let result = sqlx::query(
            "UPDATE loop_runs SET status = ?, phase = ?, outcome = ?, iteration = ?, attempt = ?, \
             failures = ?, task_id = ?, findings = ?, reason = ?, revision = revision + 1, \
             finished_at = CASE WHEN ? = 'finished' THEN CURRENT_TIMESTAMP END \
             WHERE id = ? AND revision = ? AND status <> 'finished'",
        )
        .bind(status)
        .bind(match run.phase {
            LoopPhase::Baseline => "baseline",
            LoopPhase::Implement => "implement",
            LoopPhase::Review => "review",
        })
        .bind(run.outcome.map(outcome_name))
        .bind(run.iteration)
        .bind(run.attempt)
        .bind(run.failures)
        .bind(&run.task_id)
        .bind(&run.findings)
        .bind(&run.reason)
        .bind(status)
        .bind(&run.id)
        .bind(i64::try_from(run.revision).unwrap_or(i64::MAX))
        .execute(self.store.writer())
        .await?;
        if result.rows_affected() != 1 {
            return Err(Error::Conflict(
                "The Loop run changed; reload it before continuing".into(),
            ));
        }
        self.store.touch();
        self.get(&run.id).await
    }

    pub(super) async fn finish(
        &self,
        mut run: LoopRun,
        outcome: LoopOutcome,
        reason: Option<String>,
    ) -> Result<LoopRun> {
        run.status = LoopStatus::Finished;
        run.outcome = Some(outcome);
        run.reason = reason;
        self.update(&run).await
    }

    pub async fn cancel(&self, run_id: &str) -> Result<()> {
        loop {
            let run = self.get(run_id).await?;
            if run.status == LoopStatus::Finished {
                return Ok(());
            }
            let task = run.task_id.clone();
            match self.finish(run, LoopOutcome::Canceled, None).await {
                Ok(_) => {
                    if let Some(task) = task {
                        self.cancel_child(&task).await?;
                    }
                    return Ok(());
                }
                Err(error) if error.kind() == crate::ErrorKind::Conflict => continue,
                Err(error) => return Err(error),
            }
        }
    }
}

pub(crate) async fn publish_on(
    connection: &mut SqliteConnection,
    definition: &LoopDefinition,
) -> Result<()> {
    let payload = serde_json::to_string(definition)?;
    let digest = format!("{:x}", Sha256::digest(payload.as_bytes()));
    sqlx::query(
        "INSERT INTO loop_definitions (id, revision, payload, digest) VALUES (?1, \
         (SELECT COALESCE(MAX(revision), 0) + 1 FROM loop_definitions WHERE id = ?1), ?2, ?3)",
    )
    .bind(&definition.id)
    .bind(&payload)
    .bind(&digest)
    .execute(&mut *connection)
    .await?;
    sqlx::query("DELETE FROM loop_retired WHERE id = ?")
        .bind(&definition.id)
        .execute(connection)
        .await?;
    Ok(())
}

pub(super) fn outcome_name(outcome: LoopOutcome) -> &'static str {
    match outcome {
        LoopOutcome::Done => "done",
        LoopOutcome::NoOp => "no_op",
        LoopOutcome::Blocked => "blocked",
        LoopOutcome::Failed => "failed",
        LoopOutcome::Exhausted => "exhausted",
        LoopOutcome::Stalled => "stalled",
        LoopOutcome::Canceled => "canceled",
    }
}

fn revision_row(row: &SqliteRow) -> Result<LoopRevision> {
    Ok(LoopRevision {
        revision: row.try_get::<i64, _>("revision")?.unsigned_abs(),
        digest: row.try_get("digest")?,
        created_at: row.try_get("created_at")?,
        definition: serde_json::from_str(row.try_get("payload")?)?,
    })
}

fn run_row(row: &SqliteRow) -> Result<LoopRun> {
    Ok(LoopRun {
        id: row.try_get("id")?,
        definition_id: row.try_get("definition_id")?,
        request_id: row.try_get("request_id")?,
        definition: serde_json::from_str(row.try_get("definition_snapshot")?)?,
        status: variant(row.try_get("status")?)?,
        phase: variant(row.try_get("phase")?)?,
        outcome: row
            .try_get::<Option<String>, _>("outcome")?
            .map(variant)
            .transpose()?,
        iteration: row.try_get("iteration")?,
        attempt: row.try_get("attempt")?,
        failures: row.try_get("failures")?,
        revision: row.try_get::<i64, _>("revision")?.unsigned_abs(),
        budget_account_id: row.try_get("budget_account_id")?,
        task_id: row.try_get("task_id")?,
        findings: row.try_get("findings")?,
        reason: row.try_get("reason")?,
        created_at: row.try_get("created_at")?,
        finished_at: row.try_get("finished_at")?,
    })
}

fn step_row(row: &SqliteRow) -> Result<LoopStep> {
    Ok(LoopStep {
        id: row.try_get("id")?,
        iteration: row.try_get("iteration")?,
        attempt: row.try_get("attempt")?,
        kind: variant(row.try_get("kind")?)?,
        status: variant(row.try_get("status")?)?,
        task_id: row.try_get("task_id")?,
        child_run_id: row.try_get("child_run_id")?,
        fingerprint: row.try_get("fingerprint")?,
        findings_digest: row.try_get("findings_digest")?,
        detail: row.try_get("detail")?,
        created_at: row.try_get("created_at")?,
    })
}
