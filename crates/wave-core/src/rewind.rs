use crate::{
    Error, Result,
    domain::State,
    store::{Store, validate_id},
};
use serde::Serialize;
use sqlx::Row;

const FOLLOW_UP_MARKER: &str = "\n\n---\nFollow-up:\n";

#[derive(Debug, Clone, Serialize)]
pub struct Rewound {
    pub archived_events: u64,
    pub remaining_messages: usize,
    pub files_restored: bool,
}

pub async fn rewind(store: &Store, task_id: &str, seq: i64) -> Result<Rewound> {
    validate_id(task_id)?;
    let mut task = store.get(task_id).await?;
    if task.state.active() {
        return Err(Error::Conflict(
            "Wait for the task to stop before rewinding it".into(),
        ));
    }
    if task.state == State::Canceled {
        return Err(Error::Conflict("A canceled task cannot be rewound".into()));
    }
    let kind: Option<String> = sqlx::query_scalar(
        "SELECT kind FROM events WHERE task_id = ? AND seq = ? AND archived = 0",
    )
    .bind(task_id)
    .bind(seq)
    .fetch_optional(store.writer())
    .await?;
    if kind.as_deref() != Some("user_message") {
        return Err(Error::Invalid(
            "Choose a follow-up message to rewind to".into(),
        ));
    }
    let rows = sqlx::query(
        "SELECT payload FROM events WHERE task_id = ? AND archived = 0 AND kind = 'user_message' \
         AND seq < ? ORDER BY seq",
    )
    .bind(task_id)
    .bind(seq)
    .fetch_all(store.writer())
    .await?;
    let mut remaining = Vec::new();
    for row in rows {
        let payload: serde_json::Value = serde_json::from_str(row.try_get("payload")?)?;
        if let Some(text) = payload.as_str() {
            remaining.push(text.to_owned());
        }
    }
    let base = task
        .prompt
        .split(FOLLOW_UP_MARKER)
        .next()
        .unwrap_or_default()
        .to_owned();
    let mut prompt = base;
    for text in &remaining {
        prompt.push_str(FOLLOW_UP_MARKER);
        prompt.push_str(text);
    }
    let archived = sqlx::query("UPDATE events SET archived = 1 WHERE task_id = ? AND seq >= ?")
        .bind(task_id)
        .bind(seq)
        .execute(store.writer())
        .await?
        .rows_affected();
    sqlx::query(
        "UPDATE sessions SET resume_mode = 'none' \
         WHERE run_id IN (SELECT id FROM runs WHERE task_id = ?)",
    )
    .bind(task_id)
    .execute(store.writer())
    .await?;
    task.prompt = prompt;
    task.follow_up = None;
    task.state = State::Planned;
    task.reason = None;
    task.permission_pending = None;
    store.save(&task).await?;
    store
        .record(
            task_id,
            "rewind",
            &serde_json::json!({"to_seq": seq, "archived": archived, "files_restored": false}),
        )
        .await?;
    store.touch();
    Ok(Rewound {
        archived_events: archived,
        remaining_messages: remaining.len(),
        files_restored: false,
    })
}
