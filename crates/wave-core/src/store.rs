use crate::{
    Error, Result,
    domain::{Evidence, State, Task},
};
use sqlx::{
    Row, SqlitePool,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};
use std::{path::Path, time::Duration};

#[derive(Clone)]
pub struct Store {
    pool: SqlitePool,
}

impl Store {
    pub async fn open(root: &Path) -> Result<Self> {
        let directory = root.join(".waveos");
        std::fs::create_dir_all(&directory)?;
        let options = SqliteConnectOptions::new()
            .filename(directory.join("state.db"))
            .create_if_missing(true)
            .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal)
            .busy_timeout(Duration::from_secs(5));
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await?;
        sqlx::raw_sql("CREATE TABLE IF NOT EXISTS tasks (id TEXT PRIMARY KEY, payload TEXT NOT NULL, reserved_cost INTEGER NOT NULL DEFAULT 0, reserved_tokens INTEGER NOT NULL DEFAULT 0); CREATE TABLE IF NOT EXISTS events (seq INTEGER PRIMARY KEY AUTOINCREMENT, task_id TEXT NOT NULL, kind TEXT NOT NULL, payload TEXT NOT NULL, created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP); CREATE TABLE IF NOT EXISTS documents (kind TEXT NOT NULL, key TEXT NOT NULL, payload TEXT NOT NULL, PRIMARY KEY(kind, key)); PRAGMA user_version = 1;").execute(&pool).await?;
        Ok(Self { pool })
    }

    pub async fn documents(&self, kind: &str) -> Result<Vec<serde_json::Value>> {
        sqlx::query("SELECT payload FROM documents WHERE kind = ? ORDER BY key")
            .bind(kind)
            .fetch_all(&self.pool)
            .await?
            .into_iter()
            .map(|row| Ok(serde_json::from_str(row.try_get("payload")?)?))
            .collect()
    }

    pub async fn document(&self, kind: &str, key: &str) -> Result<Option<serde_json::Value>> {
        let row = sqlx::query("SELECT payload FROM documents WHERE kind = ? AND key = ?")
            .bind(kind)
            .bind(key)
            .fetch_optional(&self.pool)
            .await?;
        row.map(|row| Ok(serde_json::from_str(row.try_get("payload")?)?))
            .transpose()
    }

    pub async fn put_document(
        &self,
        kind: &str,
        key: &str,
        value: &serde_json::Value,
    ) -> Result<()> {
        validate_id(key)?;
        sqlx::query("INSERT INTO documents(kind,key,payload) VALUES(?,?,?) ON CONFLICT(kind,key) DO UPDATE SET payload=excluded.payload").bind(kind).bind(key).bind(serde_json::to_string(value)?).execute(&self.pool).await?;
        Ok(())
    }

    pub async fn delete_document(&self, kind: &str, key: &str) -> Result<()> {
        sqlx::query("DELETE FROM documents WHERE kind=? AND key=?")
            .bind(kind)
            .bind(key)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn close(&self) {
        self.pool.close().await;
    }

    pub async fn insert(&self, task: &Task) -> Result<()> {
        validate_id(&task.id)?;
        sqlx::query("INSERT INTO tasks (id, payload) VALUES (?, ?)")
            .bind(&task.id)
            .bind(serde_json::to_string(task)?)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn insert_batch(&self, tasks: &[Task]) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        for task in tasks {
            validate_id(&task.id)?;
            sqlx::query("INSERT INTO tasks (id, payload) VALUES (?, ?)")
                .bind(&task.id)
                .bind(serde_json::to_string(task)?)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn delete_task(&self, id: &str) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM events WHERE task_id=?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM tasks WHERE id=?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn get(&self, id: &str) -> Result<Task> {
        let row = sqlx::query("SELECT payload FROM tasks WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?
            .ok_or_else(|| Error::Invalid(format!("Unknown task: {id}")))?;
        Ok(serde_json::from_str(row.try_get("payload")?)?)
    }

    pub async fn list(&self) -> Result<Vec<Task>> {
        sqlx::query("SELECT payload FROM tasks ORDER BY id")
            .fetch_all(&self.pool)
            .await?
            .into_iter()
            .map(|row| Ok(serde_json::from_str(row.try_get("payload")?)?))
            .collect()
    }

    pub async fn save(&self, task: &Task) -> Result<()> {
        let result = sqlx::query("UPDATE tasks SET payload = ? WHERE id = ?")
            .bind(serde_json::to_string(task)?)
            .bind(&task.id)
            .execute(&self.pool)
            .await?;
        if result.rows_affected() != 1 {
            return Err(Error::Invalid("Task disappeared".into()));
        }
        Ok(())
    }

    pub async fn transition(&self, id: &str, next: State, reason: Option<String>) -> Result<Task> {
        let mut tx = self.pool.begin().await?;
        let row = sqlx::query("SELECT payload FROM tasks WHERE id = ?")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
        let previous: String = row.try_get("payload")?;
        let mut task: Task = serde_json::from_str(&previous)?;
        if !task.state.can_transition(next) {
            return Err(Error::Invalid(format!(
                "Invalid transition {:?} -> {next:?}",
                task.state
            )));
        }
        task.state = next;
        task.reason = reason;
        let payload = serde_json::to_string(&task)?;
        let result = sqlx::query("UPDATE tasks SET payload = ? WHERE id = ? AND payload = ?")
            .bind(&payload)
            .bind(id)
            .bind(&previous)
            .execute(&mut *tx)
            .await?;
        if result.rows_affected() != 1 {
            return Err(Error::Invalid("Concurrent state transition".into()));
        }
        sqlx::query("INSERT INTO events (task_id, kind, payload) VALUES (?, 'state', ?)")
            .bind(id)
            .bind(&payload)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(task)
    }

    pub async fn reserve(&self, id: &str, cost: u64, tokens: u64) -> Result<()> {
        let cost = i64::try_from(cost).map_err(|_| Error::Invalid("Cost overflow".into()))?;
        let tokens = i64::try_from(tokens).map_err(|_| Error::Invalid("Token overflow".into()))?;
        let result = sqlx::query("UPDATE tasks SET reserved_cost = ?, reserved_tokens = ? WHERE id = ? AND reserved_cost = 0 AND reserved_tokens = 0 AND json_extract(payload, '$.spent_micros') + ? <= json_extract(payload, '$.cost_ceiling_micros') AND json_extract(payload, '$.used_tokens') + ? <= json_extract(payload, '$.token_budget')").bind(cost).bind(tokens).bind(id).bind(cost).bind(tokens).execute(&self.pool).await?;
        if result.rows_affected() != 1 {
            return Err(Error::Invalid(
                "Budget exhausted or another call is reserved".into(),
            ));
        }
        Ok(())
    }

    pub async fn settle(&self, id: &str, cost: u64, tokens: u64) -> Result<()> {
        let cost = i64::try_from(cost).map_err(|_| Error::Invalid("Cost overflow".into()))?;
        let tokens = i64::try_from(tokens).map_err(|_| Error::Invalid("Token overflow".into()))?;
        let result = sqlx::query("UPDATE tasks SET payload = json_set(payload, '$.spent_micros', json_extract(payload, '$.spent_micros') + ?, '$.used_tokens', json_extract(payload, '$.used_tokens') + ?), reserved_cost = 0, reserved_tokens = 0 WHERE id = ? AND (reserved_tokens > 0 OR reserved_cost > 0)").bind(cost).bind(tokens).bind(id).execute(&self.pool).await?;
        if result.rows_affected() != 1 {
            return Err(Error::Invalid("No active reservation to settle".into()));
        }
        Ok(())
    }

    pub async fn settle_reserved(&self, id: &str) -> Result<()> {
        sqlx::query("UPDATE tasks SET payload = json_set(payload, '$.spent_micros', json_extract(payload, '$.spent_micros') + reserved_cost, '$.used_tokens', json_extract(payload, '$.used_tokens') + reserved_tokens), reserved_cost = 0, reserved_tokens = 0 WHERE id = ?").bind(id).execute(&self.pool).await?;
        Ok(())
    }

    pub async fn record(&self, id: &str, kind: &str, value: &impl serde::Serialize) -> Result<()> {
        sqlx::query("INSERT INTO events (task_id, kind, payload) VALUES (?, ?, ?)")
            .bind(id)
            .bind(kind)
            .bind(serde_json::to_string(value)?)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn evidence(&self, evidence: &Evidence) -> Result<()> {
        self.record(&evidence.task_id, "evidence", evidence).await
    }

    pub async fn events(&self, id: &str) -> Result<Vec<serde_json::Value>> {
        sqlx::query("SELECT seq, kind, payload, created_at FROM events WHERE task_id = ? ORDER BY seq").bind(id).fetch_all(&self.pool).await?.into_iter().map(|row| Ok(serde_json::json!({"seq": row.try_get::<i64,_>("seq")?, "kind": row.try_get::<String,_>("kind")?, "payload": serde_json::from_str::<serde_json::Value>(row.try_get("payload")?)?, "created_at": row.try_get::<String,_>("created_at")?}))).collect()
    }
}

pub fn validate_id(id: &str) -> Result<()> {
    if id.is_empty()
        || id.len() > 80
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(Error::Invalid(
            "Task ID must contain only letters, numbers, hyphens or underscores".into(),
        ));
    }
    Ok(())
}
