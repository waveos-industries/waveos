use super::*;
use axum::extract::{Path, Query};
use serde::Deserialize;
use wave_core::{
    agent_instances::{InstanceInput, InstanceService},
    checkins::CheckinService,
    memory::{MemoryScope, MemoryService, NoteInput},
};

fn instances(app: &Shared) -> Result<InstanceService> {
    Ok(InstanceService::new(
        app.root.clone(),
        Config::load(&app.root)?,
        app.store.clone(),
    ))
}

fn checkins(app: &Shared) -> Result<CheckinService> {
    Ok(CheckinService::new(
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

pub(super) async fn check_in(app: &Shared, instance: &str, firing: &str) -> Result<()> {
    anyhow::ensure!(!app.is_stopping(), "O WaveOS está encerrando");
    let mut runs = app.runs.lock().await;
    let key = format!("checkin:{instance}");
    if runs.get(&key).is_some_and(|job| !job.is_finished()) {
        return Ok(());
    }
    let permit = app
        .capacity
        .clone()
        .try_acquire_owned()
        .map_err(|_| super::conflict("Limite de oito execuções simultâneas atingido"))?;
    let service = checkins(app)?;
    let redactor = app.redactor().await?;
    let (instance, firing) = (instance.to_owned(), firing.to_owned());
    let job = tokio::spawn(async move {
        let _permit = permit;
        if let Err(error) = service.evaluate(&instance, &firing, catalog::now()).await {
            eprintln!(
                "WaveOS: a verificação de {instance} parou: {}",
                redactor.redact(&error.to_string())
            );
        }
    });
    runs.retain(|_, job| !job.is_finished());
    runs.insert(key, job);
    Ok(())
}

pub(super) async fn list(State(app): State<Shared>) -> ApiResult<Json<Value>> {
    let value = instances(&app)?.list().await?;
    redacted(&app, value).await
}

pub(super) async fn put(
    State(app): State<Shared>,
    Json(input): Json<InstanceInput>,
) -> ApiResult<Json<Value>> {
    let value = instances(&app)?.put(input, catalog::now()).await?;
    redacted(&app, value).await
}

pub(super) async fn detail(
    State(app): State<Shared>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let service = checkins(&app)?;
    let value = json!({
        "instance": instances(&app)?.get(&id).await?,
        "checkins": service.history(&id).await?,
        "proposals": service.proposals(&id).await?,
    });
    redacted(&app, value).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Enabled {
    enabled: bool,
}

pub(super) async fn set_enabled(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Json(input): Json<Enabled>,
) -> ApiResult<Json<Value>> {
    instances(&app)?.set_enabled(&id, input.enabled).await?;
    Ok(Json(json!({"ok":true})))
}

pub(super) async fn check(
    State(app): State<Shared>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    if !instances(&app)?.get(&id).await?.enabled {
        return Err(super::conflict("Esta instância está pausada").into());
    }
    let firing = format!("manual-{}", catalog::now_nanos());
    check_in(&app, &id, &firing).await?;
    Ok(Json(json!({"accepted":firing})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Decision {
    revision: u64,
}

pub(super) async fn approve(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Json(input): Json<Decision>,
) -> ApiResult<Json<Value>> {
    let task = checkins(&app)?
        .approve(&id, input.revision, catalog::now())
        .await?;
    let started = if task.state == wave_core::domain::State::Planned {
        match tasks::spawn(&app, &task.id).await {
            Ok(()) => None,
            Err(error) => Some(app.describe(&error).await),
        }
    } else {
        None
    };
    redacted(&app, json!({"task_id":task.id,"start_error":started})).await
}

pub(super) async fn reject(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Json(input): Json<Decision>,
) -> ApiResult<Json<Value>> {
    let value = checkins(&app)?.reject(&id, input.revision).await?;
    redacted(&app, value).await
}

async fn memory(app: &Shared) -> Result<(MemoryService, MemoryScope)> {
    let profile = app.store.active_profile_id().await?;
    Ok((
        MemoryService::new(Config::load(&app.root)?, app.store.clone()),
        MemoryScope::project(&profile),
    ))
}

pub(super) async fn notes(State(app): State<Shared>) -> ApiResult<Json<Value>> {
    let (service, scope) = memory(&app).await?;
    let value = service.list(&scope).await?;
    redacted(&app, value).await
}

pub(super) async fn note_history(
    State(app): State<Shared>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let (service, scope) = memory(&app).await?;
    let value = service.history(&scope, &id).await?;
    redacted(&app, value).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Note {
    id: String,
    content: String,
    #[serde(default)]
    selected: bool,
    expected_revision: Option<u64>,
}

pub(super) async fn put_note(
    State(app): State<Shared>,
    Json(input): Json<Note>,
) -> ApiResult<Json<Value>> {
    let (service, scope) = memory(&app).await?;
    let note = NoteInput {
        id: input.id,
        content: input.content,
        author: "web".into(),
        source_run_id: None,
        selected: input.selected,
    };
    let value = service.put(&scope, note, input.expected_revision).await?;
    redacted(&app, value).await
}

#[derive(Deserialize)]
pub(super) struct Revision {
    revision: u64,
}

pub(super) async fn delete_note(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Query(query): Query<Revision>,
) -> ApiResult<Json<Value>> {
    let (service, scope) = memory(&app).await?;
    service.delete(&scope, &id, query.revision).await?;
    Ok(Json(json!({"ok":true})))
}
