use super::*;
use axum::extract::Path;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ImportInput {
    path: String,
    name: Option<String>,
}

pub(super) async fn list(State(app): State<Shared>) -> ApiResult<Json<Value>> {
    let root = app.root.clone();
    let active = root.display().to_string();
    let projects = tokio::task::spawn_blocking(move || wave_core::project::list_projects(&root))
        .await
        .map_err(|error| anyhow::anyhow!("Falha ao listar projetos: {error}"))??;
    Ok(Json(json!({ "projects": projects, "active_path": active })))
}

pub(super) async fn import(
    State(app): State<Shared>,
    Json(input): Json<ImportInput>,
) -> ApiResult<(StatusCode, Json<wave_core::project::RegisteredProject>)> {
    let project = wave_core::project::import_project(&input.path, input.name.as_deref()).await?;
    app.notify_change();
    Ok((StatusCode::CREATED, Json(project)))
}

pub(super) async fn remove(
    State(app): State<Shared>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let root = app.root.clone();
    tokio::task::spawn_blocking(move || wave_core::project::unregister_project(&id, &root))
        .await
        .map_err(|error| anyhow::anyhow!("Falha ao remover projeto: {error}"))??;
    app.notify_change();
    Ok(Json(json!({ "removed": true })))
}

pub(super) async fn activate(
    State(app): State<Shared>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let host = app
        .host
        .get()
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("Troca de projeto indisponível nesta instância"))?;
    let root = app.root.clone();
    let projects = tokio::task::spawn_blocking(move || wave_core::project::list_projects(&root))
        .await
        .map_err(|error| anyhow::anyhow!("Falha ao listar projetos: {error}"))??;
    let target = projects
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| wave_core::Error::NotFound("Projeto não encontrado".into()))?;
    if !target.exists {
        return Err(
            wave_core::Error::Invalid("Diretório do projeto não existe mais".into()).into(),
        );
    }
    let target_path = std::path::PathBuf::from(&target.path);
    wave_core::project::init(&target_path).await?;
    host.switch_to(target_path).await?;
    Ok(Json(json!({ "activated": target })))
}
