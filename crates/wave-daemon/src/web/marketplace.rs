use super::*;
use axum::extract::{Path, Query};
use serde::Deserialize;
use wave_core::marketplace::{
    BrowsePage, BrowseQuery, CatalogEntry, MarketplaceSource, RefreshResult, SectionsResponse,
    SourceKind, source,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SectionsQuery {
    #[serde(default)]
    per_section: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AddSourceQuery {
    #[serde(default)]
    dry_run: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AddSource {
    name: String,
    location: String,
    #[serde(default = "default_custom")]
    kind: SourceKind,
    #[serde(default = "default_true")]
    enabled: bool,
}

fn default_custom() -> SourceKind {
    SourceKind::Custom
}

fn default_true() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ToggleSource {
    enabled: bool,
}

pub(super) async fn browse(
    State(app): State<Shared>,
    Query(query): Query<BrowseQuery>,
) -> ApiResult<Json<BrowsePage>> {
    Ok(Json(app.store.browse_marketplace(&query).await?))
}

pub(super) async fn sections(
    State(app): State<Shared>,
    Query(query): Query<SectionsQuery>,
) -> ApiResult<Json<SectionsResponse>> {
    Ok(Json(
        app.store
            .marketplace_sections(query.per_section.unwrap_or(6))
            .await?,
    ))
}

pub(super) async fn entry(
    State(app): State<Shared>,
    Path((source_name, entry_id)): Path<(String, String)>,
) -> ApiResult<Json<CatalogEntry>> {
    Ok(Json(
        app.store.marketplace_entry(&source_name, &entry_id).await?,
    ))
}

pub(super) async fn refresh(State(app): State<Shared>) -> ApiResult<Json<Vec<RefreshResult>>> {
    Ok(Json(app.store.refresh_marketplace().await?))
}

pub(super) async fn list_sources(
    State(app): State<Shared>,
) -> ApiResult<Json<Vec<MarketplaceSource>>> {
    Ok(Json(app.store.marketplace_sources().await?))
}

pub(super) async fn add_source(
    State(app): State<Shared>,
    Query(query): Query<AddSourceQuery>,
    Json(input): Json<AddSource>,
) -> ApiResult<Json<Value>> {
    if query.dry_run {
        let fetched = source::fetch(&input.name, &input.location)
            .await
            .map_err(|failure| anyhow::anyhow!(failure.message))?;
        return Ok(Json(json!({
            "dry_run": true,
            "name": input.name,
            "entries": fetched.entries.len(),
            "document_digest": fetched.document_digest,
        })));
    }
    let created = app
        .store
        .add_marketplace_source(&input.name, input.kind, &input.location, input.enabled)
        .await?;
    let refresh = if created.enabled {
        Some(app.store.refresh_marketplace_source(&created.name).await?)
    } else {
        None
    };
    let updated = app.store.marketplace_source(&created.name).await?;
    Ok(Json(json!({"source": updated, "refresh": refresh})))
}

pub(super) async fn toggle_source(
    State(app): State<Shared>,
    Path(name): Path<String>,
    Json(input): Json<ToggleSource>,
) -> ApiResult<Json<MarketplaceSource>> {
    Ok(Json(
        app.store
            .set_marketplace_source_enabled(&name, input.enabled)
            .await?,
    ))
}

pub(super) async fn remove_source(
    State(app): State<Shared>,
    Path(name): Path<String>,
) -> ApiResult<Json<Value>> {
    app.store.remove_marketplace_source(&name).await?;
    Ok(Json(json!({"ok": true})))
}

pub(super) async fn refresh_source(
    State(app): State<Shared>,
    Path(name): Path<String>,
) -> ApiResult<Json<RefreshResult>> {
    Ok(Json(app.store.refresh_marketplace_source(&name).await?))
}

pub(super) async fn icon(
    State(app): State<Shared>,
    Path(file): Path<String>,
) -> ApiResult<Response> {
    if !source::is_safe_icon_file(&file) {
        return Err(ApiError::from(wave_core::Error::Invalid(
            "Invalid catalog icon filename".into(),
        )));
    }
    let icons_dir = app.root.join("catalog").join("icons");
    let path = icons_dir.join(&file);
    if !path.is_file() {
        return Err(ApiError::from(wave_core::Error::NotFound(format!(
            "Unknown catalog icon: {file}"
        ))));
    }
    let bytes = tokio::fs::read(&path).await.map_err(anyhow::Error::from)?;
    let content_type = if file.ends_with(".svg") {
        "image/svg+xml"
    } else {
        "image/png"
    };
    let response = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CACHE_CONTROL, "public, max-age=3600")
        .header("x-content-type-options", "nosniff")
        .body(axum::body::Body::from(bytes))
        .map_err(anyhow::Error::from)?;
    Ok(response)
}
