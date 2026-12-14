use crate::{
    Error, Result,
    budget::UsageLimit,
    domain::{Evidence, State, Task},
    supervision::Fence,
};
use sqlx::{
    Connection, Row, Sqlite, SqliteConnection, SqlitePool, Transaction,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};
use std::{collections::BTreeSet, path::Path, sync::Arc, time::Duration};
use tokio::sync::watch;

const INSERT_EVENT: &str = "INSERT INTO events (task_id, kind, payload, run_id, attempt, turn_id) \
     VALUES (?1, ?2, ?3, \
         (SELECT id FROM runs WHERE task_id = ?1 AND status = 'active'), \
         (SELECT json_extract(tasks.payload, '$.attempts') FROM tasks \
             JOIN runs ON runs.task_id = tasks.id AND runs.status = 'active' \
             WHERE tasks.id = ?1), \
         (SELECT turns.id FROM turns \
             JOIN sessions ON sessions.id = turns.session_id \
             JOIN runs ON runs.id = sessions.run_id AND runs.status = 'active' \
             WHERE runs.task_id = ?1 AND turns.status = 'active'))";

#[derive(Clone)]
pub struct Store {
    writer: SqlitePool,
    reader: SqlitePool,
    options: SqliteConnectOptions,
    changes: Arc<watch::Sender<u64>>,
    cancels: Arc<watch::Sender<BTreeSet<String>>>,
    fence: Option<Arc<Fence>>,
}

pub struct ChangeProbe {
    connection: SqliteConnection,
}

pub struct QueuedMessages {
    tx: Transaction<'static, Sqlite>,
    task: Task,
    messages: Vec<String>,
    store: Store,
}

impl QueuedMessages {
    pub fn task(&self) -> &Task {
        &self.task
    }

    pub fn messages(&self) -> &[String] {
        &self.messages
    }

    pub async fn commit(mut self, task: &Task, text: &str) -> Result<()> {
        if task.id != self.task.id {
            return Err(Error::Invalid(
                "Queued messages belong to another task".into(),
            ));
        }
        sqlx::query("UPDATE tasks SET payload = ? WHERE id = ?")
            .bind(serde_json::to_string(task)?)
            .bind(&task.id)
            .execute(&mut *self.tx)
            .await?;
        sqlx::query(INSERT_EVENT)
            .bind(&task.id)
            .bind("user_message")
            .bind(serde_json::to_string(text)?)
            .execute(&mut *self.tx)
            .await?;
        sqlx::query("DELETE FROM queued_messages WHERE task_id = ?")
            .bind(&task.id)
            .execute(&mut *self.tx)
            .await?;
        self.tx.commit().await?;
        self.store.touch();
        Ok(())
    }
}

impl ChangeProbe {
    pub async fn version(&mut self) -> Result<i64> {
        Ok(sqlx::query_scalar("PRAGMA data_version")
            .fetch_one(&mut self.connection)
            .await?)
    }

    pub async fn close(self) -> Result<()> {
        Ok(self.connection.close().await?)
    }
}

impl Store {
    pub async fn open(root: &Path) -> Result<Self> {
        let directory = crate::project::state_dir(root)?;
        let options = SqliteConnectOptions::new()
            .filename(directory.join("state.db"))
            .create_if_missing(true)
            .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal)
            .busy_timeout(Duration::from_secs(5));
        let writer = SqlitePoolOptions::new()
            .max_connections(1)
            .after_connect(|connection, _| Box::pin(fence_newer_schema(connection)))
            .before_acquire(|connection, _| {
                Box::pin(async move { fence_newer_schema(connection).await.map(|()| true) })
            })
            .connect_with(options.clone())
            .await?;
        crate::migrations::apply(&writer).await?;
        let options = options.create_if_missing(false);
        let reader = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(options.clone().read_only(true))
            .await?;
        let (changes, _) = watch::channel(0);
        let (cancels, _) = watch::channel(BTreeSet::new());
        let store = Self {
            writer,
            reader,
            options,
            changes: Arc::new(changes),
            cancels: Arc::new(cancels),
            fence: None,
        };
        store.ensure_builtin_marketplaces().await?;
        store.import_agent_documents().await?;
        Ok(store)
    }

    pub async fn ensure_current_schema(&self) -> Result<()> {
        let version: i64 = sqlx::query_scalar("PRAGMA user_version")
            .fetch_one(&self.reader)
            .await?;
        crate::migrations::supported(version).map(|_| ())
    }

    pub(crate) fn reader(&self) -> &SqlitePool {
        &self.reader
    }

    pub(crate) fn writer(&self) -> &SqlitePool {
        &self.writer
    }

    pub(crate) fn fenced(&self, fence: Fence) -> Self {
        Self {
            fence: Some(Arc::new(fence)),
            ..self.clone()
        }
    }

    pub(crate) async fn begin(&self) -> Result<Transaction<'static, Sqlite>> {
        let mut tx = self.writer.begin_with("BEGIN IMMEDIATE").await?;
        if let Some(fence) = &self.fence {
            fence.check(&mut tx).await?;
        }
        Ok(tx)
    }

    pub(crate) fn touch(&self) {
        self.changes
            .send_modify(|version| *version = version.wrapping_add(1));
    }

    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.changes.subscribe()
    }

    pub fn request_cancel(&self, id: &str) {
        self.cancels.send_modify(|pending| {
            pending.insert(id.to_owned());
        });
    }

    pub fn clear_cancel(&self, id: &str) {
        self.cancels.send_if_modified(|pending| pending.remove(id));
    }

    pub async fn canceled(&self, id: &str) {
        let mut pending = self.cancels.subscribe();
        if pending
            .wait_for(|pending| pending.contains(id))
            .await
            .is_err()
        {
            std::future::pending::<()>().await;
        }
    }

    pub async fn change_probe(&self) -> Result<ChangeProbe> {
        Ok(ChangeProbe {
            connection: SqliteConnection::connect_with(&self.options.clone().read_only(true))
                .await?,
        })
    }

    pub async fn documents(&self, kind: &str) -> Result<Vec<serde_json::Value>> {
        sqlx::query("SELECT payload FROM documents WHERE kind = ? ORDER BY key")
            .bind(kind)
            .fetch_all(&self.reader)
            .await?
            .into_iter()
            .map(|row| Ok(serde_json::from_str(row.try_get("payload")?)?))
            .collect()
    }

    pub async fn keyed_documents(&self, kind: &str) -> Result<Vec<(String, String)>> {
        sqlx::query("SELECT key, payload FROM documents WHERE kind = ? ORDER BY key")
            .bind(kind)
            .fetch_all(&self.reader)
            .await?
            .into_iter()
            .map(|row| Ok((row.try_get("key")?, row.try_get("payload")?)))
            .collect()
    }

    pub async fn document(&self, kind: &str, key: &str) -> Result<Option<serde_json::Value>> {
        let row = sqlx::query("SELECT payload FROM documents WHERE kind = ? AND key = ?")
            .bind(kind)
            .bind(key)
            .fetch_optional(&self.reader)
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
        sqlx::query(
            "INSERT INTO documents(kind, key, payload) VALUES(?, ?, ?) \
             ON CONFLICT(kind, key) DO UPDATE SET payload = excluded.payload",
        )
        .bind(kind)
        .bind(key)
        .bind(serde_json::to_string(value)?)
        .execute(&self.writer)
        .await?;
        self.touch();
        Ok(())
    }

    pub async fn delete_document(&self, kind: &str, key: &str) -> Result<()> {
        sqlx::query("DELETE FROM documents WHERE kind=? AND key=?")
            .bind(kind)
            .bind(key)
            .execute(&self.writer)
            .await?;
        self.touch();
        Ok(())
    }

    pub async fn close(&self) {
        self.reader.close().await;
        self.writer.close().await;
    }

    pub async fn enqueue_message(&self, task_id: &str, text: &str) -> Result<usize> {
        let mut tx = self.begin().await?;
        sqlx::query("INSERT INTO queued_messages (task_id, text) VALUES (?, ?)")
            .bind(task_id)
            .bind(text)
            .execute(&mut *tx)
            .await?;
        let count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM queued_messages WHERE task_id = ?")
                .bind(task_id)
                .fetch_one(&mut *tx)
                .await?;
        let position = usize::try_from(count)
            .map_err(|_| Error::Invalid("Queued message count exceeds usize".into()))?;
        tx.commit().await?;
        self.touch();
        Ok(position)
    }

    pub async fn take_queued_messages(&self, task_id: &str) -> Result<Vec<String>> {
        let mut tx = self.begin().await?;
        let messages =
            sqlx::query_scalar("SELECT text FROM queued_messages WHERE task_id = ? ORDER BY id")
                .bind(task_id)
                .fetch_all(&mut *tx)
                .await?;
        sqlx::query("DELETE FROM queued_messages WHERE task_id = ?")
            .bind(task_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        self.touch();
        Ok(messages)
    }

    pub async fn queued_count(&self, task_id: &str) -> Result<usize> {
        let count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM queued_messages WHERE task_id = ?")
                .bind(task_id)
                .fetch_one(&self.reader)
                .await?;
        usize::try_from(count)
            .map_err(|_| Error::Invalid("Queued message count exceeds usize".into()))
    }

    pub async fn queued_messages(&self, task_id: &str) -> Result<QueuedMessages> {
        let mut tx = self.begin().await?;
        let payload: String = sqlx::query_scalar("SELECT payload FROM tasks WHERE id = ?")
            .bind(task_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| Error::NotFound(format!("Unknown task: {task_id}")))?;
        let messages =
            sqlx::query_scalar("SELECT text FROM queued_messages WHERE task_id = ? ORDER BY id")
                .bind(task_id)
                .fetch_all(&mut *tx)
                .await?;
        Ok(QueuedMessages {
            tx,
            task: serde_json::from_str(&payload)?,
            messages,
            store: self.clone(),
        })
    }

    pub async fn insert(&self, task: &Task) -> Result<()> {
        validate_id(&task.id)?;
        sqlx::query("INSERT INTO tasks (id, payload) VALUES (?, ?)")
            .bind(&task.id)
            .bind(serde_json::to_string(task)?)
            .execute(&self.writer)
            .await?;
        self.touch();
        Ok(())
    }

    pub async fn insert_batch(&self, tasks: &[Task]) -> Result<()> {
        let mut tx = self.writer.begin().await?;
        for task in tasks {
            validate_id(&task.id)?;
            sqlx::query("INSERT INTO tasks (id, payload) VALUES (?, ?)")
                .bind(&task.id)
                .bind(serde_json::to_string(task)?)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        self.touch();
        Ok(())
    }

    pub async fn delete_task(&self, id: &str) -> Result<()> {
        let mut tx = self.writer.begin().await?;
        sqlx::query("DELETE FROM events WHERE task_id=?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM tasks WHERE id=?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        self.touch();
        Ok(())
    }

    pub async fn get(&self, id: &str) -> Result<Task> {
        let row = sqlx::query("SELECT payload FROM tasks WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.reader)
            .await?
            .ok_or_else(|| Error::NotFound(format!("Unknown task: {id}")))?;
        Ok(serde_json::from_str(row.try_get("payload")?)?)
    }

    pub async fn list(&self) -> Result<Vec<Task>> {
        sqlx::query("SELECT payload FROM tasks ORDER BY id")
            .fetch_all(&self.reader)
            .await?
            .into_iter()
            .map(|row| Ok(serde_json::from_str(row.try_get("payload")?)?))
            .collect()
    }

    pub async fn any_active(&self) -> Result<bool> {
        let active: i64 = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM tasks WHERE json_extract(payload, '$.state') \
             IN ('Slicing', 'Routing', 'InProgress', 'Verifying'))",
        )
        .fetch_one(&self.reader)
        .await?;
        Ok(active != 0)
    }

    pub async fn active_ids(&self) -> Result<Vec<String>> {
        Ok(sqlx::query_scalar(
            "SELECT id FROM tasks WHERE json_extract(payload, '$.state') \
             IN ('Slicing', 'Routing', 'InProgress', 'Verifying') ORDER BY id",
        )
        .fetch_all(&self.reader)
        .await?)
    }

    pub async fn save(&self, task: &Task) -> Result<()> {
        let mut tx = self.begin().await?;
        let result = sqlx::query("UPDATE tasks SET payload = ? WHERE id = ?")
            .bind(serde_json::to_string(task)?)
            .bind(&task.id)
            .execute(&mut *tx)
            .await?;
        if result.rows_affected() != 1 {
            return Err(Error::Invalid("Task disappeared".into()));
        }
        tx.commit().await?;
        self.touch();
        Ok(())
    }

    pub async fn transition(&self, id: &str, next: State, reason: Option<String>) -> Result<Task> {
        let mut tx = self.begin().await?;
        let row = sqlx::query("SELECT payload FROM tasks WHERE id = ?")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
        let previous: String = row.try_get("payload")?;
        let mut task: Task = serde_json::from_str(&previous)?;
        if !task.state.can_transition(next) {
            return Err(Error::Conflict(format!(
                "Invalid transition {:?} -> {next:?}",
                task.state
            )));
        }
        if next == State::Done {
            crate::delegation::refuse_unfinished_children(&mut tx, id).await?;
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
        sqlx::query(INSERT_EVENT)
            .bind(id)
            .bind("state")
            .bind(&payload)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        self.touch();
        Ok(task)
    }

    pub async fn reserve(&self, id: &str, cost: u64, tokens: u64) -> Result<()> {
        let cost = i64::try_from(cost).map_err(|_| Error::Invalid("Cost overflow".into()))?;
        let tokens = i64::try_from(tokens).map_err(|_| Error::Invalid("Token overflow".into()))?;
        let mut tx = self.begin().await?;
        let result = sqlx::query(
            "UPDATE tasks SET reserved_cost = ?, reserved_tokens = ? \
             WHERE id = ? AND reserved_cost = 0 AND reserved_tokens = 0 \
             AND json_extract(payload, '$.spent_micros') + ? \
                 + (SELECT COALESCE(SUM(COALESCE(actual_cost, held_cost)), 0) \
                    FROM run_relations WHERE parent_task_id = tasks.id) \
                 <= json_extract(payload, '$.cost_ceiling_micros') \
             AND json_extract(payload, '$.used_tokens') + ? \
                 + (SELECT COALESCE(SUM(COALESCE(actual_tokens, held_tokens)), 0) \
                    FROM run_relations WHERE parent_task_id = tasks.id) \
                 <= json_extract(payload, '$.token_budget')",
        )
        .bind(cost)
        .bind(tokens)
        .bind(id)
        .bind(cost)
        .bind(tokens)
        .execute(&mut *tx)
        .await?;
        if result.rows_affected() != 1 {
            return Err(Error::Invalid(
                "Budget exhausted or another call is reserved".into(),
            ));
        }
        crate::budget::reserve_for_task(
            &mut tx,
            id,
            UsageLimit {
                cost_micros: cost.unsigned_abs(),
                tokens: tokens.unsigned_abs(),
            },
        )
        .await?;
        tx.commit().await?;
        self.touch();
        Ok(())
    }

    pub async fn settle(&self, id: &str, cost: u64, tokens: u64) -> Result<()> {
        let cost = i64::try_from(cost).map_err(|_| Error::Invalid("Cost overflow".into()))?;
        let tokens = i64::try_from(tokens).map_err(|_| Error::Invalid("Token overflow".into()))?;
        let mut tx = self.begin().await?;
        sqlx::query(
            "INSERT INTO run_usage (run_id, attempt, cost_micros, tokens) \
             SELECT runs.id, json_extract(tasks.payload, '$.attempts'), ?, ? \
             FROM tasks JOIN runs ON runs.task_id = tasks.id AND runs.status = 'active' \
             WHERE tasks.id = ? AND (tasks.reserved_tokens > 0 OR tasks.reserved_cost > 0)",
        )
        .bind(cost)
        .bind(tokens)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        let result = sqlx::query(
            "UPDATE tasks SET payload = json_set(payload, \
                 '$.spent_micros', json_extract(payload, '$.spent_micros') + ?, \
                 '$.used_tokens', json_extract(payload, '$.used_tokens') + ?), \
             reserved_cost = 0, reserved_tokens = 0 \
             WHERE id = ? AND (reserved_tokens > 0 OR reserved_cost > 0)",
        )
        .bind(cost)
        .bind(tokens)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        if result.rows_affected() != 1 {
            return Err(Error::Invalid("No active reservation to settle".into()));
        }
        crate::budget::settle_for_task(&mut tx, id, Some((cost, tokens))).await?;
        tx.commit().await?;
        self.touch();
        Ok(())
    }

    pub async fn settle_reserved(&self, id: &str) -> Result<()> {
        let mut tx = self.begin().await?;
        sqlx::query(
            "INSERT INTO run_usage (run_id, attempt, cost_micros, tokens) \
             SELECT runs.id, json_extract(tasks.payload, '$.attempts'), \
                 tasks.reserved_cost, tasks.reserved_tokens \
             FROM tasks JOIN runs ON runs.task_id = tasks.id AND runs.status = 'active' \
             WHERE tasks.id = ? AND (tasks.reserved_tokens > 0 OR tasks.reserved_cost > 0)",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE tasks SET payload = json_set(payload, \
                 '$.spent_micros', json_extract(payload, '$.spent_micros') + reserved_cost, \
                 '$.used_tokens', json_extract(payload, '$.used_tokens') + reserved_tokens), \
             reserved_cost = 0, reserved_tokens = 0 WHERE id = ?",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
        crate::budget::settle_for_task(&mut tx, id, None).await?;
        tx.commit().await?;
        self.touch();
        Ok(())
    }

    pub async fn record(&self, id: &str, kind: &str, value: &impl serde::Serialize) -> Result<()> {
        let payload = serde_json::to_string(value)?;
        let mut tx = self.begin().await?;
        sqlx::query(INSERT_EVENT)
            .bind(id)
            .bind(kind)
            .bind(payload)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn evidence(&self, evidence: &Evidence) -> Result<()> {
        self.record(&evidence.task_id, "evidence", evidence).await
    }

    pub async fn has_evidence(&self, id: &str, phase: &str, command: &[String]) -> Result<bool> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM events WHERE task_id = ? AND kind = 'evidence' \
             AND json_extract(payload, '$.phase') = ? \
             AND json_extract(payload, '$.command') = json(?))",
        )
        .bind(id)
        .bind(phase)
        .bind(serde_json::to_string(command)?)
        .fetch_one(&self.reader)
        .await?)
    }

    pub async fn activity(&self, since: &str) -> Result<serde_json::Value> {
        let rows = sqlx::query(
            "SELECT task_id, kind, created_at FROM (SELECT seq, task_id, kind, created_at \
             FROM events WHERE archived = 0 AND created_at >= datetime(?) \
             ORDER BY seq DESC LIMIT 20000) ORDER BY seq",
        )
        .bind(since)
        .fetch_all(&self.reader)
        .await?;
        let mut tasks = serde_json::Map::new();
        for row in rows {
            let event = serde_json::json!({
                "at": row.try_get::<String, _>("created_at")?,
                "kind": row.try_get::<String, _>("kind")?,
            });
            if let Some(events) = tasks
                .entry(row.try_get::<String, _>("task_id")?)
                .or_insert_with(|| serde_json::Value::Array(Vec::new()))
                .as_array_mut()
            {
                events.push(event);
            }
        }
        Ok(serde_json::Value::Object(tasks))
    }

    pub async fn daily_spend(&self, since: &str) -> Result<serde_json::Value> {
        sqlx::query(
            "SELECT date(created_at, 'localtime') AS day, SUM(cost_micros) AS cost, \
             SUM(tokens) AS tokens FROM run_usage WHERE created_at >= datetime(?) \
             GROUP BY day ORDER BY day",
        )
        .bind(since)
        .fetch_all(&self.reader)
        .await?
        .into_iter()
        .map(|row| {
            Ok(serde_json::json!({
                "day": row.try_get::<String, _>("day")?,
                "cost_micros": row.try_get::<i64, _>("cost")?,
                "tokens": row.try_get::<i64, _>("tokens")?,
            }))
        })
        .collect::<Result<Vec<_>>>()
        .map(serde_json::Value::Array)
    }

    pub async fn events(&self, id: &str) -> Result<Vec<serde_json::Value>> {
        sqlx::query(
            "SELECT seq, kind, payload, created_at, run_id, attempt, turn_id FROM events \
             WHERE task_id = ? AND archived = 0 ORDER BY seq",
        )
        .bind(id)
        .fetch_all(&self.reader)
        .await?
        .into_iter()
        .map(|row| {
            Ok(serde_json::json!({
                "seq": row.try_get::<i64, _>("seq")?,
                "kind": row.try_get::<String, _>("kind")?,
                "payload": serde_json::from_str::<serde_json::Value>(row.try_get("payload")?)?,
                "created_at": row.try_get::<String, _>("created_at")?,
                "run_id": row.try_get::<Option<String>, _>("run_id")?,
                "attempt": row.try_get::<Option<i64>, _>("attempt")?,
                "turn_id": row.try_get::<Option<String>, _>("turn_id")?,
            }))
        })
        .collect()
    }
}

async fn fence_newer_schema(connection: &mut SqliteConnection) -> sqlx::Result<()> {
    let version: i64 = sqlx::query_scalar("PRAGMA user_version")
        .fetch_one(&mut *connection)
        .await?;
    if crate::migrations::supported(version).is_err() {
        sqlx::query("PRAGMA query_only = ON")
            .execute(connection)
            .await?;
    }
    Ok(())
}

pub fn validate_id(id: &str) -> Result<()> {
    if id.is_empty()
        || id.len() > 80
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(Error::Invalid(
            "IDs must contain only letters, numbers, hyphens or underscores (up to 80 characters)"
                .into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn queued_messages_survive_reopening_the_store() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).await.unwrap();
        store
            .insert(&Task::new("TASK-Q".into(), "fixture".into(), 1, 1))
            .await
            .unwrap();
        assert_eq!(store.enqueue_message("TASK-Q", "one").await.unwrap(), 1);
        assert_eq!(store.enqueue_message("TASK-Q", "two").await.unwrap(), 2);
        drop(store);
        let reopened = Store::open(dir.path()).await.unwrap();
        assert_eq!(reopened.queued_count("TASK-Q").await.unwrap(), 2);
        assert_eq!(
            reopened.take_queued_messages("TASK-Q").await.unwrap(),
            ["one", "two"]
        );
    }

    #[tokio::test]
    async fn concurrent_takes_return_each_queued_message_only_once() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).await.unwrap();
        store
            .insert(&Task::new("TASK-Q".into(), "fixture".into(), 1, 1))
            .await
            .unwrap();
        store.enqueue_message("TASK-Q", "one").await.unwrap();
        store.enqueue_message("TASK-Q", "two").await.unwrap();
        let other = Store::open(dir.path()).await.unwrap();
        let (first, second) = tokio::join!(
            store.take_queued_messages("TASK-Q"),
            other.take_queued_messages("TASK-Q")
        );
        let first = first.unwrap();
        let second = second.unwrap();
        assert!(first.is_empty() || second.is_empty());
        assert_eq!([first, second].concat(), ["one", "two"]);
        assert!(
            store
                .take_queued_messages("TASK-Q")
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn failed_follow_up_commit_preserves_the_task_and_queue() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).await.unwrap();
        let task = Task::new("TASK-Q".into(), "fixture".into(), 1, 1);
        store.insert(&task).await.unwrap();
        store.enqueue_message("TASK-Q", "one").await.unwrap();
        sqlx::query("CREATE TRIGGER reject_user_message BEFORE INSERT ON events WHEN NEW.kind = 'user_message' BEGIN SELECT RAISE(ABORT, 'rejected'); END")
            .execute(store.writer()).await.unwrap();
        let queued = store.queued_messages("TASK-Q").await.unwrap();
        let mut updated = queued.task().clone();
        updated.prompt = "changed".into();
        assert!(queued.commit(&updated, "one").await.is_err());
        assert_eq!(store.get("TASK-Q").await.unwrap().prompt, task.prompt);
        assert_eq!(store.take_queued_messages("TASK-Q").await.unwrap(), ["one"]);
    }

    #[tokio::test]
    async fn deleting_a_task_cascades_to_its_queued_messages() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).await.unwrap();
        for id in ["TASK-Q", "TASK-R"] {
            store
                .insert(&Task::new(id.into(), "fixture".into(), 1, 1))
                .await
                .unwrap();
            store.enqueue_message(id, "one").await.unwrap();
        }
        store.delete_task("TASK-Q").await.unwrap();
        assert_eq!(store.queued_count("TASK-Q").await.unwrap(), 0);
        assert_eq!(store.take_queued_messages("TASK-R").await.unwrap(), ["one"]);
    }

    #[tokio::test]
    async fn reads_proceed_while_a_write_transaction_is_open() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).await.unwrap();
        store
            .insert(&Task::new("TASK-1".into(), "fixture".into(), 1, 1))
            .await
            .unwrap();
        let mut tx = store.writer().begin_with("BEGIN IMMEDIATE").await.unwrap();
        sqlx::query("INSERT INTO tasks (id, payload) VALUES ('TASK-2', '{}')")
            .execute(&mut *tx)
            .await
            .unwrap();
        let visible = tokio::time::timeout(Duration::from_secs(2), store.list())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(visible.len(), 1);
        tx.rollback().await.unwrap();
    }

    #[tokio::test]
    async fn reader_connections_cannot_write() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).await.unwrap();
        let attempt =
            sqlx::query("INSERT INTO documents (kind, key, payload) VALUES ('k', 'v', '{}')")
                .execute(store.reader())
                .await;
        assert!(attempt.is_err());
    }

    #[tokio::test]
    async fn snapshot_relevant_writes_notify_subscribers_and_event_appends_do_not() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).await.unwrap();
        let mut changes = store.subscribe();
        changes.borrow_and_update();
        store
            .record("TASK-1", "agent_chunk", &"text")
            .await
            .unwrap();
        assert!(!changes.has_changed().unwrap());
        store
            .insert(&Task::new("TASK-1".into(), "fixture".into(), 1, 1))
            .await
            .unwrap();
        assert!(changes.has_changed().unwrap());
        changes.borrow_and_update();
        store
            .put_document("agents", "custom", &serde_json::json!({}))
            .await
            .unwrap();
        assert!(changes.has_changed().unwrap());
    }

    #[tokio::test]
    async fn an_open_store_stops_writing_once_a_newer_binary_migrates_the_database() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).await.unwrap();
        store
            .insert(&Task::new("TASK-1".into(), "fixture".into(), 1, 1))
            .await
            .unwrap();
        store.ensure_current_schema().await.unwrap();
        let mut newer = SqliteConnection::connect_with(&store.options)
            .await
            .unwrap();
        sqlx::query("PRAGMA user_version = 9999")
            .execute(&mut newer)
            .await
            .unwrap();
        newer.close().await.unwrap();
        let schema = store.ensure_current_schema().await.unwrap_err();
        assert!(schema.to_string().contains("newer WaveOS version"));
        assert!(
            store
                .insert(&Task::new("TASK-2".into(), "fixture".into(), 1, 1))
                .await
                .is_err()
        );
        assert!(
            store
                .put_document("agents", "custom", &serde_json::json!({}))
                .await
                .is_err()
        );
        assert!(store.get("TASK-2").await.is_err());
    }

    #[test]
    fn invalid_ids_are_not_reported_as_task_ids() {
        let message = validate_id("bad id").unwrap_err().to_string();
        assert!(!message.contains("Task"));
        assert!(message.contains("letters, numbers, hyphens or underscores"));
    }

    #[tokio::test]
    async fn change_probe_sees_commits_from_other_connections() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).await.unwrap();
        let mut probe = store.change_probe().await.unwrap();
        let before = probe.version().await.unwrap();
        let other = Store::open(dir.path()).await.unwrap();
        other
            .insert(&Task::new("TASK-1".into(), "fixture".into(), 1, 1))
            .await
            .unwrap();
        assert_ne!(probe.version().await.unwrap(), before);
        probe.close().await.unwrap();
    }
}
