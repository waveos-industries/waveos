use crate::{
    Error, Result,
    context::compact,
    runs::variant,
    store::{Store, validate_id},
};
use serde::{Deserialize, Serialize};
use sqlx::{Row, sqlite::SqliteRow};

pub const MAX_TURN_PAGE: u32 = 200;
const MAX_INPUT_BYTES: usize = 64_000;
const MAX_TRANSCRIPT_BYTES: usize = 16_000;
const SELECT_SESSION: &str = "SELECT id, run_id, provider_session_id, resume_mode, created_at, parent_session_id, \
     lineage_kind FROM sessions";
const SELECT_TURN: &str = "SELECT id, session_id, ordinal, status, input, provider_session_id, \
     started_at, finished_at FROM turns";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResumeMode {
    None,
    Native,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnStatus {
    Active,
    Completed,
    Failed,
    Canceled,
    Uncertain,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub run_id: String,
    pub provider_session_id: Option<String>,
    pub resume_mode: ResumeMode,
    pub created_at: String,
    #[serde(default)]
    pub parent_session_id: Option<String>,
    #[serde(default)]
    pub lineage_kind: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NativeSession {
    pub session_id: String,
    pub provider_session_id: String,
    pub snapshot: Option<serde_json::Value>,
    pub workspace: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Turn {
    pub id: String,
    pub session_id: String,
    pub ordinal: u64,
    pub status: TurnStatus,
    pub input: String,
    pub provider_session_id: Option<String>,
    pub started_at: String,
    pub finished_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TurnPage {
    pub turns: Vec<Turn>,
    pub next: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct TurnInput {
    pub text: String,
}

impl TurnInput {
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into() }
    }
}

#[derive(Debug, Clone)]
pub struct ProviderSession {
    pub id: String,
    pub resumable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContinuationMode {
    Native,
    Replay,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Continuation {
    pub mode: ContinuationMode,
    pub provider_session_id: Option<String>,
    pub transcript: Option<String>,
}

#[derive(Clone)]
pub struct SessionService {
    store: Store,
}

impl SessionService {
    pub fn new(store: Store) -> Self {
        Self { store }
    }

    pub async fn ensure(&self, run_id: &str) -> Result<Session> {
        validate_id(run_id)?;
        let mut tx = self.store.begin().await?;
        sqlx::query(
            "INSERT INTO sessions (id, run_id) \
             SELECT 'SES-' || lower(hex(randomblob(16))), id FROM runs \
             WHERE id = ? AND status = 'active' ON CONFLICT (run_id) DO NOTHING",
        )
        .bind(run_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        self.store.touch();
        self.for_run(run_id)
            .await?
            .ok_or_else(|| Error::Conflict(format!("Run {run_id} cannot open a session")))
    }

    pub async fn for_run(&self, run_id: &str) -> Result<Option<Session>> {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "{SELECT_SESSION} WHERE run_id = ?"
        )))
        .bind(run_id)
        .fetch_optional(self.store.reader())
        .await?
        .as_ref()
        .map(session_row)
        .transpose()
    }

    pub async fn link_lineage(&self, session_id: &str, parent_session_id: &str) -> Result<()> {
        validate_id(session_id)?;
        validate_id(parent_session_id)?;
        sqlx::query(
            "UPDATE sessions SET parent_session_id = ?, lineage_kind = 'fork' \
             WHERE id = ? AND parent_session_id IS NULL",
        )
        .bind(parent_session_id)
        .bind(session_id)
        .execute(self.store.writer())
        .await?;
        self.store.touch();
        Ok(())
    }

    pub async fn latest_native(&self, task_id: &str) -> Result<Option<NativeSession>> {
        validate_id(task_id)?;
        let row = sqlx::query(
            "SELECT sessions.id AS session_id, sessions.provider_session_id AS provider_session_id, \
                    runs.config_snapshot AS config_snapshot, runs.workspace AS workspace \
             FROM sessions JOIN runs ON runs.id = sessions.run_id \
             WHERE runs.task_id = ? AND runs.status = 'finished' \
               AND sessions.resume_mode = 'native' AND sessions.provider_session_id IS NOT NULL \
             ORDER BY runs.started_at DESC, runs.rowid DESC LIMIT 1",
        )
        .bind(task_id)
        .fetch_optional(self.store.reader())
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let snapshot: Option<String> = row.try_get("config_snapshot")?;
        Ok(Some(NativeSession {
            session_id: row.try_get("session_id")?,
            provider_session_id: row.try_get("provider_session_id")?,
            snapshot: snapshot
                .map(|text| serde_json::from_str(&text))
                .transpose()?,
            workspace: row.try_get("workspace")?,
        }))
    }

    pub async fn get(&self, session_id: &str) -> Result<Session> {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "{SELECT_SESSION} WHERE id = ?"
        )))
        .bind(session_id)
        .fetch_optional(self.store.reader())
        .await?
        .as_ref()
        .map(session_row)
        .transpose()?
        .ok_or_else(|| Error::NotFound(format!("Unknown session: {session_id}")))
    }

    pub async fn prompt(&self, session_id: &str, input: TurnInput) -> Result<Turn> {
        let mut tx = self.store.begin().await?;
        let running: Option<bool> = sqlx::query_scalar(
            "SELECT runs.status = 'active' FROM sessions \
             JOIN runs ON runs.id = sessions.run_id WHERE sessions.id = ?",
        )
        .bind(session_id)
        .fetch_optional(&mut *tx)
        .await?;
        match running {
            None => return Err(Error::NotFound(format!("Unknown session: {session_id}"))),
            Some(false) => {
                return Err(Error::Conflict(
                    "The run of this session is already finished".into(),
                ));
            }
            Some(true) => {}
        }
        let id: String = sqlx::query_scalar(
            "INSERT INTO turns (id, session_id, ordinal, input) \
             VALUES ('TURN-' || lower(hex(randomblob(16))), ?1, \
                 (SELECT COALESCE(MAX(ordinal), 0) + 1 FROM turns WHERE session_id = ?1), ?2) \
             RETURNING id",
        )
        .bind(session_id)
        .bind(compact(&input.text, MAX_INPUT_BYTES))
        .fetch_one(&mut *tx)
        .await
        .map_err(|error| match &error {
            sqlx::Error::Database(database) if database.is_unique_violation() => {
                Error::Conflict("This session already has an active turn".into())
            }
            _ => Error::Database(error),
        })?;
        let row = sqlx::query(sqlx::AssertSqlSafe(format!("{SELECT_TURN} WHERE id = ?")))
            .bind(&id)
            .fetch_one(&mut *tx)
            .await?;
        let turn = turn_row(&row)?;
        tx.commit().await?;
        self.store.touch();
        Ok(turn)
    }

    pub async fn complete(&self, turn_id: &str, provider: Option<&ProviderSession>) -> Result<()> {
        let mut tx = self.store.begin().await?;
        let result = sqlx::query(
            "UPDATE turns SET status = 'completed', provider_session_id = ?, \
             finished_at = CURRENT_TIMESTAMP WHERE id = ? AND status = 'active'",
        )
        .bind(provider.map(|provider| provider.id.as_str()))
        .bind(turn_id)
        .execute(&mut *tx)
        .await?;
        if result.rows_affected() != 1 {
            return Err(Error::Conflict(format!("Turn {turn_id} is not active")));
        }
        if let Some(provider) = provider {
            sqlx::query(
                "UPDATE sessions SET provider_session_id = ?, resume_mode = ? \
                 WHERE id = (SELECT session_id FROM turns WHERE id = ?)",
            )
            .bind(&provider.id)
            .bind(if provider.resumable { "native" } else { "none" })
            .bind(turn_id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        self.store.touch();
        Ok(())
    }

    pub async fn turns(
        &self,
        session_id: &str,
        after: Option<u64>,
        limit: u32,
    ) -> Result<TurnPage> {
        self.get(session_id).await?;
        let limit = limit.clamp(1, MAX_TURN_PAGE);
        let after = i64::try_from(after.unwrap_or(0))
            .map_err(|_| Error::Invalid("Cursor is out of range".into()))?;
        let mut turns = sqlx::query(sqlx::AssertSqlSafe(format!(
            "{SELECT_TURN} WHERE session_id = ? AND ordinal > ? ORDER BY ordinal LIMIT ?"
        )))
        .bind(session_id)
        .bind(after)
        .bind(i64::from(limit) + 1)
        .fetch_all(self.store.reader())
        .await?
        .iter()
        .map(turn_row)
        .collect::<Result<Vec<_>>>()?;
        let more = turns.len() > limit as usize;
        turns.truncate(limit as usize);
        let next = turns.last().filter(|_| more).map(|turn| turn.ordinal);
        Ok(TurnPage { turns, next })
    }

    pub async fn continuation(
        &self,
        session_id: &str,
        mode: ContinuationMode,
    ) -> Result<Continuation> {
        let session = self.get(session_id).await?;
        match mode {
            ContinuationMode::Native => {
                if session.resume_mode != ResumeMode::Native
                    || session.provider_session_id.is_none()
                {
                    return Err(Error::Invalid(
                        "This provider session does not support native resume; request an explicit replay instead"
                            .into(),
                    ));
                }
                Ok(Continuation {
                    mode,
                    provider_session_id: session.provider_session_id,
                    transcript: None,
                })
            }
            ContinuationMode::Replay => {
                let rows = sqlx::query(
                    "SELECT turns.ordinal, turns.status, turns.input, \
                     COALESCE((SELECT group_concat(json_extract(payload, '$'), '') FROM events \
                         WHERE turn_id = turns.id AND kind = 'agent_summary' AND archived = 0), '') AS output \
                     FROM turns WHERE session_id = ? ORDER BY ordinal",
                )
                .bind(session_id)
                .fetch_all(self.store.reader())
                .await?;
                let mut transcript = String::new();
                for row in rows {
                    transcript.push_str(&format!(
                        "Turn {} ({})\nInput:\n{}\nOutput:\n{}\n\n",
                        row.try_get::<i64, _>("ordinal")?,
                        row.try_get::<String, _>("status")?,
                        row.try_get::<String, _>("input")?,
                        row.try_get::<String, _>("output")?,
                    ));
                }
                Ok(Continuation {
                    mode,
                    provider_session_id: None,
                    transcript: Some(compact(&transcript, MAX_TRANSCRIPT_BYTES)),
                })
            }
        }
    }
}

fn session_row(row: &SqliteRow) -> Result<Session> {
    Ok(Session {
        id: row.try_get("id")?,
        run_id: row.try_get("run_id")?,
        provider_session_id: row.try_get("provider_session_id")?,
        resume_mode: variant(row.try_get("resume_mode")?)?,
        created_at: row.try_get("created_at")?,
        parent_session_id: row.try_get("parent_session_id")?,
        lineage_kind: row.try_get("lineage_kind")?,
    })
}

fn turn_row(row: &SqliteRow) -> Result<Turn> {
    Ok(Turn {
        id: row.try_get("id")?,
        session_id: row.try_get("session_id")?,
        ordinal: u64::try_from(row.try_get::<i64, _>("ordinal")?)
            .map_err(|_| Error::Invalid("Turn ordinal is out of range".into()))?,
        status: variant(row.try_get("status")?)?,
        input: row.try_get("input")?,
        provider_session_id: row.try_get("provider_session_id")?,
        started_at: row.try_get("started_at")?,
        finished_at: row.try_get("finished_at")?,
    })
}
