use super::*;
use axum::extract::Path;
use serde::Deserialize;
use wave_core::connections::{ConnectionBinding, ConnectionService};

fn service(app: &Shared) -> ConnectionService {
    ConnectionService::new(app.store.clone(), app.secrets.clone())
}

async fn redacted(app: &Shared, value: impl serde::Serialize) -> ApiResult<Json<Value>> {
    let mut value = serde_json::to_value(value)?;
    app.redactor().await?.redact_json(&mut value);
    Ok(Json(value))
}

pub(super) async fn list(State(app): State<Shared>) -> ApiResult<Json<Value>> {
    let profile = app.store.active_profile().await?.id;
    let connections = service(&app).list(&profile).await?;
    redacted(&app, json!({ "connections": connections })).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Binding {
    id: String,
    extension: String,
    server: String,
    #[serde(default)]
    required_scopes: Vec<String>,
}

pub(super) async fn bind(
    State(app): State<Shared>,
    Json(input): Json<Binding>,
) -> ApiResult<Json<Value>> {
    let connection = service(&app)
        .bind(ConnectionBinding {
            profile_id: app.store.active_profile().await?.id,
            id: input.id,
            extension: input.extension,
            server: input.server,
            required_scopes: input.required_scopes,
        })
        .await?;
    redacted(&app, connection).await
}

pub(super) async fn inspect(
    State(app): State<Shared>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let profile = app.store.active_profile().await?.id;
    let status = service(&app).inspect(&profile, &id).await?;
    redacted(&app, status).await
}

pub(super) async fn disconnect(
    State(app): State<Shared>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let profile = app.store.active_profile().await?.id;
    service(&app).disconnect(&profile, &id).await?;
    Ok(Json(json!({"ok":true})))
}
