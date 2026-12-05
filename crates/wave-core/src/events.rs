use crate::{Result, store::Store};
use serde::{Deserialize, Serialize};
use sqlx::{Row, SqliteConnection, sqlite::SqliteRow};

pub const MAX_EVENT_PAGE: u32 = 500;
pub const EVENT_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventScope {
    pub profile_id: String,
}

impl EventScope {
    pub fn profile(profile_id: &str) -> Self {
        Self {
            profile_id: profile_id.to_owned(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntityRef {
    pub kind: String,
    pub id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventEnvelope<T = serde_json::Value> {
    pub event_id: String,
    pub sequence: u64,
    pub timestamp: String,
    pub schema_version: u32,
    pub profile_id: String,
    pub entity: EntityRef,
    pub kind: String,
    pub payload: T,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventPage {
    pub events: Vec<EventEnvelope>,
    pub cursor: u64,
    pub has_more: bool,
    pub resync_required: bool,
}

#[derive(Clone)]
pub struct EventStore {
    store: Store,
}

impl EventStore {
    pub fn new(store: Store) -> Self {
        Self { store }
    }

    pub async fn read(
        &self,
        scope: &EventScope,
        after: Option<u64>,
        limit: u32,
    ) -> Result<EventPage> {
        let limit = limit.clamp(1, MAX_EVENT_PAGE);
        let mut tx = self.store.reader().begin().await?;
        let latest = latest_sequence(&mut tx).await?;
        let oldest: Option<i64> = sqlx::query_scalar("SELECT MIN(sequence) FROM domain_events")
            .fetch_one(&mut *tx)
            .await?;
        let floor = oldest.map_or(latest, |oldest| oldest.unsigned_abs().saturating_sub(1));
        if let Some(after) = after
            && (after < floor || after > latest)
        {
            return Ok(EventPage {
                events: Vec::new(),
                cursor: latest,
                has_more: false,
                resync_required: true,
            });
        }
        let after = after.unwrap_or(floor);
        let mut events = sqlx::query(
            "SELECT sequence, event_id, created_at, version, profile_id, entity_kind, entity_id, \
             kind, payload FROM domain_events \
             WHERE sequence > ? AND profile_id IN ('', ?) ORDER BY sequence LIMIT ?",
        )
        .bind(i64::try_from(after).unwrap_or(i64::MAX))
        .bind(&scope.profile_id)
        .bind(i64::from(limit) + 1)
        .fetch_all(&mut *tx)
        .await?
        .iter()
        .map(envelope)
        .collect::<Result<Vec<_>>>()?;
        let has_more = events.len() > limit as usize;
        events.truncate(limit as usize);
        let cursor = match events.last() {
            Some(event) if has_more => event.sequence,
            _ => latest,
        };
        Ok(EventPage {
            events,
            cursor,
            has_more,
            resync_required: false,
        })
    }
}

pub(crate) async fn latest_sequence(connection: &mut SqliteConnection) -> Result<u64> {
    let latest: Option<i64> =
        sqlx::query_scalar("SELECT seq FROM sqlite_sequence WHERE name = 'domain_events'")
            .fetch_optional(connection)
            .await?;
    Ok(latest.map_or(0, i64::unsigned_abs))
}

fn envelope(row: &SqliteRow) -> Result<EventEnvelope> {
    Ok(EventEnvelope {
        event_id: row.try_get("event_id")?,
        sequence: row.try_get::<i64, _>("sequence")?.unsigned_abs(),
        timestamp: row.try_get("created_at")?,
        schema_version: row.try_get("version")?,
        profile_id: row.try_get("profile_id")?,
        entity: EntityRef {
            kind: row.try_get("entity_kind")?,
            id: row.try_get("entity_id")?,
        },
        kind: row.try_get("kind")?,
        payload: serde_json::from_str(&row.try_get::<String, _>("payload")?)?,
    })
}
