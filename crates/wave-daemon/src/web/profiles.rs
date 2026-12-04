use super::*;
use axum::extract::Path;
use serde::Deserialize;
use wave_core::profile::Profile;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NewProfile {
    id: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Rename {
    name: String,
}

pub(super) async fn list(State(app): State<Shared>) -> ApiResult<Json<Vec<Profile>>> {
    Ok(Json(app.store.profiles().await?))
}

pub(super) async fn create(
    State(app): State<Shared>,
    Json(input): Json<NewProfile>,
) -> ApiResult<Json<Profile>> {
    Ok(Json(
        app.store.create_profile(&input.id, &input.name).await?,
    ))
}

pub(super) async fn rename(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Json(input): Json<Rename>,
) -> ApiResult<Json<Profile>> {
    Ok(Json(app.store.rename_profile(&id, &input.name).await?))
}

pub(super) async fn activate(
    State(app): State<Shared>,
    Path(id): Path<String>,
) -> ApiResult<Json<Profile>> {
    Ok(Json(app.store.activate_profile(&id).await?))
}

pub(super) async fn remove(
    State(app): State<Shared>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    app.store.delete_profile(&id).await?;
    Ok(Json(json!({"ok":true})))
}
