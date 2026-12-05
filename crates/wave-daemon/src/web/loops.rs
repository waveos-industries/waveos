use super::*;
use axum::extract::Path;
use serde::Deserialize;
use wave_core::loops::{LoopDefinition, LoopService, LoopStatus, ReviewAction, ReviewDecision};

fn service(app: &Shared) -> Result<LoopService> {
    Ok(LoopService::new(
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

pub(super) async fn drive(app: &Shared, run_id: &str) -> Result<()> {
    anyhow::ensure!(!app.is_stopping(), "O WaveOS está encerrando");
    anyhow::ensure!(
        !app.terminal_active
            .load(std::sync::atomic::Ordering::Acquire),
        super::conflict(
            "Um comando manual está em execução; aguarde ou interrompa antes de iniciar um agente"
        )
    );
    let mut runs = app.runs.lock().await;
    if runs.get(run_id).is_some_and(|job| !job.is_finished()) {
        return Ok(());
    }
    let permit = app
        .capacity
        .clone()
        .try_acquire_owned()
        .map_err(|_| super::conflict("Limite de oito execuções simultâneas atingido"))?;
    let loops = service(app)?;
    let redactor = app.redactor().await?;
    let id = run_id.to_owned();
    let job = tokio::spawn(async move {
        let _permit = permit;
        if let Err(error) = loops.drive(&id).await {
            eprintln!(
                "WaveOS: o Loop {id} parou: {}",
                redactor.redact(&error.to_string())
            );
        }
    });
    runs.retain(|_, job| !job.is_finished());
    runs.insert(run_id.to_owned(), job);
    Ok(())
}

pub(super) async fn list(State(app): State<Shared>) -> ApiResult<Json<Value>> {
    let loops = service(&app)?;
    let value = json!({
        "definitions": loops.definitions().await?,
        "runs": loops.list().await?,
    });
    redacted(&app, value).await
}

pub(super) async fn publish(
    State(app): State<Shared>,
    Json(definition): Json<LoopDefinition>,
) -> ApiResult<Json<Value>> {
    let published = service(&app)?.publish(definition).await?;
    redacted(&app, published).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Start {
    request_id: String,
}

pub(super) async fn start(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Json(input): Json<Start>,
) -> ApiResult<Json<Value>> {
    let run = service(&app)?.start(&id, &input.request_id).await?;
    if run.status == LoopStatus::Running {
        drive(&app, &run.id).await?;
    }
    redacted(&app, run).await
}

pub(super) async fn detail(
    State(app): State<Shared>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let detail = service(&app)?.detail(&id).await?;
    redacted(&app, detail).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Decision {
    revision: u64,
    action: ReviewAction,
    #[serde(default)]
    findings: String,
}

pub(super) async fn decide(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Json(input): Json<Decision>,
) -> ApiResult<Json<Value>> {
    let decision = ReviewDecision {
        action: input.action,
        actor: "web".into(),
        findings: input.findings,
    };
    let run = service(&app)?.decide(&id, input.revision, decision).await?;
    if run.status == LoopStatus::Running {
        drive(&app, &run.id).await?;
    }
    redacted(&app, run).await
}

pub(super) async fn resume(
    State(app): State<Shared>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let run = service(&app)?.get(&id).await?;
    drive(&app, &run.id).await?;
    Ok(Json(json!({"accepted":id})))
}

pub(super) async fn cancel(
    State(app): State<Shared>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    service(&app)?.cancel(&id).await?;
    Ok(Json(json!({"ok":true})))
}
