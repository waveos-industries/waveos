use super::*;
use axum::extract::Path;
use serde::Deserialize;
use wave_core::{
    delegation::{ChildRequest, DelegationService},
    handoff::HandoffService,
};

fn delegation(app: &Shared) -> DelegationService {
    DelegationService::new(app.root.clone(), app.store.clone())
}

fn handoffs(app: &Shared) -> Result<HandoffService> {
    Ok(HandoffService::new(
        app.root.clone(),
        Config::load(&app.root)?,
        app.store.clone(),
    ))
}

async fn redacted(app: &Shared, value: impl serde::Serialize) -> ApiResult<Json<Value>> {
    let mut value = serde_json::to_value(value)?;
    app.redactor().await?.redact_json(&mut value);
    Ok(Json(value))
}

pub(super) async fn spawn(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Json(request): Json<ChildRequest>,
) -> ApiResult<Json<Value>> {
    let child = delegation(&app).spawn(&id, request).await?;
    redacted(&app, child).await
}

pub(super) async fn join(
    State(app): State<Shared>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let summary = delegation(&app).join(&id).await?;
    redacted(&app, summary).await
}

pub(super) async fn links(State(app): State<Shared>) -> ApiResult<Json<Value>> {
    let links = delegation(&app).links().await?;
    redacted(&app, links).await
}

pub(super) async fn cancel(
    State(app): State<Shared>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let summary = delegation(&app).cancel(&id).await?;
    redacted(&app, summary).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Prepare {
    agent_id: String,
}

pub(super) async fn prepare(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Json(input): Json<Prepare>,
) -> ApiResult<Json<Value>> {
    let preview = handoffs(&app)?.prepare(&id, &input.agent_id).await?;
    redacted(&app, preview).await
}

pub(super) async fn confirm(
    State(app): State<Shared>,
    Path(digest): Path<String>,
) -> ApiResult<Json<Value>> {
    let handoff = handoffs(&app)?.confirm(&digest).await?;
    redacted(&app, handoff).await
}
