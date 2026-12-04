use super::*;
use axum::extract::{Path, Query};
use serde::Deserialize;
use wave_core::{
    config::Config,
    extensions::lifecycle::{
        self, BatchUpdateItem, ExtensionView, InstallRequest, InstallResult, PreviewRequest,
        PreviewResponse, UpdateRequest, UpdateResult,
    },
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Enablement {
    #[serde(default)]
    profile_id: Option<String>,
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SetInput {
    #[serde(default)]
    profile_id: Option<String>,
    value: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ScopeQuery {
    #[serde(default)]
    profile_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BatchUpdate {
    items: Vec<BatchEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BatchEntry {
    name: String,
    #[serde(flatten)]
    request: UpdateRequest,
}

async fn resolve_profile(app: &Shared, explicit: Option<String>) -> Result<String> {
    match explicit {
        Some(id) => Ok(id),
        None => Ok(app.store.active_profile_id().await?),
    }
}

pub(super) async fn list(
    State(app): State<Shared>,
    Query(query): Query<ScopeQuery>,
) -> ApiResult<Json<Vec<ExtensionView>>> {
    let profile = resolve_profile(&app, query.profile_id).await?;
    Ok(Json(lifecycle::list_views(&app.store, &profile).await?))
}

pub(super) async fn preview(
    State(app): State<Shared>,
    Json(input): Json<PreviewRequest>,
) -> ApiResult<Json<PreviewResponse>> {
    Ok(Json(lifecycle::preview_install(&app.root, &input).await?))
}

pub(super) async fn install(
    State(app): State<Shared>,
    Json(mut input): Json<InstallRequest>,
) -> ApiResult<Json<InstallResult>> {
    if input.profile_id.is_empty() {
        input.profile_id = app.store.active_profile_id().await?;
    }
    let config = Config::load(&app.root)?;
    let result = lifecycle::install(&app.root, &app.store, &config.trust, &input).await?;
    Ok(Json(result))
}

pub(super) async fn update(
    State(app): State<Shared>,
    Path(name): Path<String>,
    Json(input): Json<UpdateRequest>,
) -> ApiResult<Json<UpdateResult>> {
    let config = Config::load(&app.root)?;
    let result = lifecycle::update(&app.root, &app.store, &config.trust, &name, &input).await?;
    Ok(Json(result))
}

pub(super) async fn batch_update(
    State(app): State<Shared>,
    Json(input): Json<BatchUpdate>,
) -> ApiResult<Json<Vec<BatchUpdateItem>>> {
    let config = Config::load(&app.root)?;
    let pairs: Vec<(String, UpdateRequest)> = input
        .items
        .into_iter()
        .map(|entry| (entry.name, entry.request))
        .collect();
    Ok(Json(
        lifecycle::batch_update(&app.root, &app.store, &config.trust, &pairs).await,
    ))
}

pub(super) async fn enablement(
    State(app): State<Shared>,
    Path(name): Path<String>,
    Json(input): Json<Enablement>,
) -> ApiResult<Json<Value>> {
    let profile = resolve_profile(&app, input.profile_id).await?;
    app.store
        .set_extension_enabled(&name, &profile, input.enabled)
        .await?;
    Ok(Json(
        json!({"ok": true, "enabled": input.enabled, "profile_id": profile}),
    ))
}

pub(super) async fn set_input(
    State(app): State<Shared>,
    Path((name, input_id)): Path<(String, String)>,
    Json(input): Json<SetInput>,
) -> ApiResult<Json<Value>> {
    let profile = resolve_profile(&app, input.profile_id).await?;
    app.store
        .set_extension_input(&name, &profile, &input_id, Some(&input.value))
        .await?;
    Ok(Json(json!({"ok": true})))
}

pub(super) async fn delete_input(
    State(app): State<Shared>,
    Path((name, input_id)): Path<(String, String)>,
    Query(query): Query<ScopeQuery>,
) -> ApiResult<Json<Value>> {
    let profile = resolve_profile(&app, query.profile_id).await?;
    app.store
        .set_extension_input(&name, &profile, &input_id, None)
        .await?;
    Ok(Json(json!({"ok": true})))
}

pub(super) async fn remove(
    State(app): State<Shared>,
    Path(name): Path<String>,
    Query(query): Query<ScopeQuery>,
) -> ApiResult<Json<Value>> {
    let profile = resolve_profile(&app, query.profile_id).await?;
    let removed_package = lifecycle::remove(&app.root, &app.store, &name, &profile).await?;
    Ok(Json(
        json!({"ok": true, "removed_package": removed_package}),
    ))
}
