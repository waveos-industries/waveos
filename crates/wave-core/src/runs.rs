use crate::{
    Error, Result,
    store::{Store, validate_id},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sqlx::{Row, sqlite::SqliteRow};

const SELECT_RUN: &str = "SELECT id, task_id, profile_id, request_id, status, config_snapshot, \
     workspace, started_at, finished_at, outcome FROM runs";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Active,
    Finished,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunOutcome {
    Done,
    Failed,
    Canceled,
    Uncertain,
}

impl RunOutcome {
    fn as_str(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Canceled => "canceled",
            Self::Uncertain => "uncertain",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Run {
    pub id: String,
    pub task_id: String,
    pub profile_id: String,
    pub request_id: String,
    pub status: RunStatus,
    pub config_snapshot: Option<serde_json::Value>,
    pub workspace: Option<String>,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub outcome: Option<RunOutcome>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageEntry {
    pub attempt: u32,
    pub cost_micros: u64,
    pub tokens: u64,
    pub created_at: String,
}

#[derive(Clone)]
pub struct RunService {
    store: Store,
}

impl RunService {
    pub fn new(store: Store) -> Self {
        Self { store }
    }

    pub async fn start(&self, task_id: &str, request_id: &str) -> Result<Run> {
        validate_id(task_id)?;
        validate_id(request_id).map_err(|_| {
            Error::Invalid(
                "Request ID must contain only letters, numbers, hyphens or underscores".into(),
            )
        })?;
        let mut tx = self.store.begin().await?;
        let existing = sqlx::query(sqlx::AssertSqlSafe(format!(
            "{SELECT_RUN} WHERE task_id = ? AND request_id = ?"
        )))
        .bind(task_id)
        .bind(request_id)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(row) = existing {
            return from_row(&row);
        }
        let known: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM tasks WHERE id = ?)")
            .bind(task_id)
            .fetch_one(&mut *tx)
            .await?;
        if !known {
            return Err(Error::NotFound(format!("Unknown task: {task_id}")));
        }
        let id: String = sqlx::query_scalar(
            "INSERT INTO runs (id, task_id, profile_id, request_id) \
             VALUES ('RUN-' || lower(hex(randomblob(16))), ?, \
                 (SELECT id FROM profiles WHERE active = 1), ?) \
             RETURNING id",
        )
        .bind(task_id)
        .bind(request_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|error| match &error {
            sqlx::Error::Database(database) if database.is_unique_violation() => {
                Error::Conflict(format!("Task {task_id} already has an active run"))
            }
            _ => Error::Database(error),
        })?;
        let row = sqlx::query(sqlx::AssertSqlSafe(format!("{SELECT_RUN} WHERE id = ?")))
            .bind(&id)
            .fetch_one(&mut *tx)
            .await?;
        let run = from_row(&row)?;
        tx.commit().await?;
        self.store.touch();
        Ok(run)
    }

    pub async fn finish(&self, run_id: &str, outcome: RunOutcome) -> Result<()> {
        let mut tx = self.store.begin().await?;
        sqlx::query(
            "UPDATE turns SET status = ?, finished_at = CURRENT_TIMESTAMP \
             WHERE status = 'active' AND session_id IN \
                 (SELECT id FROM sessions WHERE run_id = ?)",
        )
        .bind(match outcome {
            RunOutcome::Done => "completed",
            RunOutcome::Failed => "failed",
            RunOutcome::Canceled => "canceled",
            RunOutcome::Uncertain => "uncertain",
        })
        .bind(run_id)
        .execute(&mut *tx)
        .await?;
        let result = sqlx::query(
            "UPDATE runs SET status = 'finished', outcome = ?, finished_at = CURRENT_TIMESTAMP \
             WHERE id = ? AND status = 'active'",
        )
        .bind(outcome.as_str())
        .bind(run_id)
        .execute(&mut *tx)
        .await?;
        if result.rows_affected() != 1 {
            drop(tx);
            self.get(run_id).await?;
            return Err(Error::Conflict(format!("Run {run_id} is already finished")));
        }
        tx.commit().await?;
        self.store.touch();
        Ok(())
    }

    pub async fn annotate(
        &self,
        run_id: &str,
        config_snapshot: &serde_json::Value,
        workspace: &str,
    ) -> Result<()> {
        let mut tx = self.store.begin().await?;
        let result = sqlx::query(
            "UPDATE runs SET config_snapshot = ?, workspace = ? \
             WHERE id = ? AND status = 'active'",
        )
        .bind(serde_json::to_string(config_snapshot)?)
        .bind(workspace)
        .bind(run_id)
        .execute(&mut *tx)
        .await?;
        if result.rows_affected() != 1 {
            return Err(Error::Conflict(format!("Run {run_id} is not active")));
        }
        tx.commit().await?;
        self.store.touch();
        Ok(())
    }

    pub async fn find(&self, task_id: &str, request_id: &str) -> Result<Option<Run>> {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "{SELECT_RUN} WHERE task_id = ? AND request_id = ?"
        )))
        .bind(task_id)
        .bind(request_id)
        .fetch_optional(self.store.reader())
        .await?
        .as_ref()
        .map(from_row)
        .transpose()
    }

    pub async fn active(&self, task_id: &str) -> Result<Option<Run>> {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "{SELECT_RUN} WHERE task_id = ? AND status = 'active'"
        )))
        .bind(task_id)
        .fetch_optional(self.store.reader())
        .await?
        .as_ref()
        .map(from_row)
        .transpose()
    }

    pub async fn active_task_ids(&self) -> Result<Vec<String>> {
        Ok(
            sqlx::query_scalar("SELECT task_id FROM runs WHERE status = 'active' ORDER BY task_id")
                .fetch_all(self.store.reader())
                .await?,
        )
    }

    pub async fn list(&self, task_id: &str) -> Result<Vec<Run>> {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "{SELECT_RUN} WHERE task_id = ? ORDER BY rowid"
        )))
        .bind(task_id)
        .fetch_all(self.store.reader())
        .await?
        .iter()
        .map(from_row)
        .collect()
    }

    pub async fn usage(&self, run_id: &str) -> Result<Vec<UsageEntry>> {
        sqlx::query(
            "SELECT attempt, cost_micros, tokens, created_at FROM run_usage \
             WHERE run_id = ? ORDER BY id",
        )
        .bind(run_id)
        .fetch_all(self.store.reader())
        .await?
        .into_iter()
        .map(|row| {
            Ok(UsageEntry {
                attempt: row.try_get::<u32, _>("attempt")?,
                cost_micros: row.try_get::<i64, _>("cost_micros")?.unsigned_abs(),
                tokens: row.try_get::<i64, _>("tokens")?.unsigned_abs(),
                created_at: row.try_get("created_at")?,
            })
        })
        .collect()
    }

    pub async fn get(&self, run_id: &str) -> Result<Run> {
        let row = sqlx::query(sqlx::AssertSqlSafe(format!("{SELECT_RUN} WHERE id = ?")))
            .bind(run_id)
            .fetch_optional(self.store.reader())
            .await?
            .ok_or_else(|| Error::NotFound(format!("Unknown run: {run_id}")))?;
        from_row(&row)
    }
}

fn from_row(row: &SqliteRow) -> Result<Run> {
    Ok(Run {
        id: row.try_get("id")?,
        task_id: row.try_get("task_id")?,
        profile_id: row.try_get("profile_id")?,
        request_id: row.try_get("request_id")?,
        status: variant(row.try_get("status")?)?,
        config_snapshot: row
            .try_get::<Option<String>, _>("config_snapshot")?
            .map(|snapshot| serde_json::from_str(&snapshot))
            .transpose()?,
        workspace: row.try_get("workspace")?,
        started_at: row.try_get("started_at")?,
        finished_at: row.try_get("finished_at")?,
        outcome: row
            .try_get::<Option<String>, _>("outcome")?
            .map(variant)
            .transpose()?,
    })
}

pub(crate) fn variant<T: DeserializeOwned>(name: String) -> Result<T> {
    Ok(serde_json::from_value(serde_json::Value::String(name))?)
}

impl Store {
    pub(crate) async fn any_active_run(&self) -> Result<bool> {
        Ok(
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM runs WHERE status = 'active')")
                .fetch_one(self.reader())
                .await?,
        )
    }
}
