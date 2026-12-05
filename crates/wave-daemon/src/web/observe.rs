use super::*;
use axum::{extract::Query, http::HeaderMap};
use serde::Deserialize;
use std::time::{SystemTime, UNIX_EPOCH};
use wave_core::{
    contracts::SnapshotService,
    events::{EventScope, EventStore},
};

const POLL: Duration = Duration::from_secs(2);

#[derive(Deserialize)]
pub(super) struct Cursor {
    after: Option<u64>,
    limit: Option<u32>,
}

async fn scope(app: &Shared) -> Result<EventScope> {
    Ok(EventScope::profile(&app.store.active_profile_id().await?))
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| i64::try_from(elapsed.as_millis()).ok())
        .unwrap_or_default()
}

async fn redacted(app: &Shared, value: impl serde::Serialize) -> Result<Value> {
    let mut value = serde_json::to_value(value)?;
    app.redactor().await?.redact_json(&mut value);
    Ok(value)
}

pub(super) async fn overview(State(app): State<Shared>) -> ApiResult<Json<Value>> {
    let snapshot = SnapshotService::new(app.store.clone())
        .read(&scope(&app).await?, now_millis())
        .await?;
    Ok(Json(redacted(&app, snapshot).await?))
}

pub(super) async fn page(
    State(app): State<Shared>,
    Query(cursor): Query<Cursor>,
) -> ApiResult<Json<Value>> {
    let page = EventStore::new(app.store.clone())
        .read(
            &scope(&app).await?,
            cursor.after,
            cursor.limit.unwrap_or(100),
        )
        .await?;
    Ok(Json(redacted(&app, page).await?))
}

struct Follow {
    app: Shared,
    scope: EventScope,
    cursor: Option<u64>,
    queued: std::collections::VecDeque<Event>,
    changes: watch::Receiver<u64>,
    shutdown: watch::Receiver<bool>,
    ended: bool,
}

impl Follow {
    async fn next(mut self) -> Option<(Event, Self)> {
        loop {
            if let Some(event) = self.queued.pop_front() {
                return Some((event, self));
            }
            if self.ended || *self.shutdown.borrow() {
                return None;
            }
            if let Err(error) = self.fill().await {
                eprintln!(
                    "WaveOS: falha ao ler eventos: {}",
                    self.app.describe(&error).await
                );
                return None;
            }
            if self.queued.is_empty() && !self.ended {
                tokio::select! {
                    _ = self.shutdown.changed() => return None,
                    _ = self.changes.changed() => {}
                    _ = tokio::time::sleep(POLL) => {}
                }
            }
        }
    }

    async fn fill(&mut self) -> Result<()> {
        let page = EventStore::new(self.app.store.clone())
            .read(&self.scope, self.cursor, 100)
            .await?;
        if page.resync_required || scope(&self.app).await? != self.scope {
            self.queued
                .push_back(Event::default().event("resync_required").data("{}"));
            self.ended = true;
            return Ok(());
        }
        for envelope in page.events {
            let sequence = envelope.sequence;
            let value = redacted(&self.app, envelope).await?;
            self.queued.push_back(
                Event::default()
                    .id(sequence.to_string())
                    .event("domain")
                    .data(value.to_string()),
            );
        }
        self.cursor = Some(page.cursor);
        Ok(())
    }
}

pub(super) async fn stream(
    State(app): State<Shared>,
    headers: HeaderMap,
    Query(cursor): Query<Cursor>,
) -> ApiResult<Sse<impl futures::Stream<Item = std::result::Result<Event, std::convert::Infallible>>>>
{
    let resume = headers
        .get("last-event-id")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse().ok())
        .or(cursor.after);
    let follow = Follow {
        scope: scope(&app).await?,
        cursor: resume,
        queued: std::collections::VecDeque::new(),
        changes: app.changes.subscribe(),
        shutdown: app.shutdown.subscribe(),
        ended: false,
        app,
    };
    let stream = futures::stream::unfold(follow, |follow| async move {
        follow
            .next()
            .await
            .map(|(event, follow)| (Ok(event), follow))
    });
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}
