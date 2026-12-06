use super::*;
use axum::extract::{Path, Query};
use serde::Deserialize;
use wave_core::{
    context::task_pack,
    domain::{State as TaskState, Task, Tier},
    store::validate_id,
    workspace::Lock,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Input {
    title: String,
    prompt: Option<String>,
    verify: Vec<String>,
    mode: Option<wave_core::domain::WorkspaceMode>,
    tier: Option<Tier>,
    agent: Option<String>,
    context: Option<Vec<String>>,
    sections: Option<Vec<String>>,
    dependencies: Option<Vec<String>>,
    cost_ceiling_micros: Option<u64>,
    token_budget: Option<u64>,
    require_red: Option<bool>,
    priority: Option<wave_core::domain::Priority>,
}

fn populate(task: &mut Task, input: Input) -> Result<()> {
    anyhow::ensure!(!input.title.trim().is_empty(), "Informe o título da tarefa");
    anyhow::ensure!(
        input.verify.first().is_some_and(|s| !s.trim().is_empty()),
        "Informe o comando de verificação como uma lista de argumentos"
    );
    task.title = input.title;
    task.prompt = input
        .prompt
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| task.title.clone());
    task.verify = input.verify;
    task.mode = input.mode;
    task.tier = input.tier;
    task.agent = input.agent;
    task.adrs = input.context.unwrap_or_default();
    task.sections = input.sections.unwrap_or_default();
    task.dependencies = input.dependencies.unwrap_or_default();
    task.require_red = input.require_red;
    if let Some(priority) = input.priority {
        task.priority = priority;
    }
    if let Some(cost) = input.cost_ceiling_micros {
        anyhow::ensure!(cost <= i64::MAX as u64, "Orçamento muito grande");
        task.cost_ceiling_micros = cost;
    }
    if let Some(tokens) = input.token_budget {
        anyhow::ensure!(
            tokens > 0 && tokens <= i64::MAX as u64,
            "Limite de tokens inválido"
        );
        task.token_budget = tokens;
    }
    Ok(())
}

async fn dependencies(app: &Shared, task: &Task) -> Result<()> {
    let mut pending = task.dependencies.clone();
    let mut seen = std::collections::HashSet::new();
    while let Some(id) = pending.pop() {
        anyhow::ensure!(id != task.id, "Ciclo nas dependências");
        if seen.insert(id.clone()) {
            pending.extend(app.store.get(&id).await?.dependencies);
        }
    }
    if let Some(id) = &task.agent {
        anyhow::ensure!(
            wave_core::agents::AgentService::new(app.store.clone())
                .get(&app.store.active_profile().await?.id, id)
                .await?
                .is_some(),
            "Agente não encontrado"
        );
    }
    Ok(())
}

fn project_prefix(root: &std::path::Path) -> String {
    let raw = root.file_name().and_then(|s| s.to_str()).unwrap_or("TASK");
    let letters: String = raw
        .chars()
        .filter(char::is_ascii_alphabetic)
        .take(4)
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if letters.len() >= 2 {
        letters
    } else {
        "TASK".to_owned()
    }
}

async fn next_task_id(root: &std::path::Path, store: &Store) -> Result<String> {
    let prefix = project_prefix(root);
    let prefix_dash = format!("{prefix}-");
    let existing = store.list().await?;
    let max_num = existing
        .iter()
        .filter_map(|task| task.id.strip_prefix(&prefix_dash))
        .filter_map(|suffix| suffix.parse::<u64>().ok())
        .max()
        .unwrap_or(0);
    Ok(format!("{prefix}-{}", max_num + 1))
}

pub(super) async fn create(
    State(app): State<Shared>,
    Json(input): Json<Input>,
) -> ApiResult<(StatusCode, Json<Task>)> {
    let config = Config::load(&app.root)?;
    let id = next_task_id(&app.root, &app.store).await?;
    let mut task = Task::new(
        id,
        String::new(),
        config.policy.cost_ceiling_micros,
        config.policy.token_budget,
    );
    populate(&mut task, input)?;
    dependencies(&app, &task).await?;
    app.store.insert(&task).await?;
    wave_core::project::export_tasks(&app.root, &app.store).await?;
    Ok((StatusCode::CREATED, Json(task)))
}

pub(super) async fn update(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Json(input): Json<Input>,
) -> ApiResult<Json<Task>> {
    validate_id(&id)?;
    let _lock = Lock::acquire(&app.root.join(format!(".waveos/locks/task-{id}.lock")))?;
    let mut task = app.store.get(&id).await?;
    if !matches!(task.state, TaskState::Planned | TaskState::NeedsYou) {
        return Err(
            anyhow::anyhow!("A tarefa precisa estar planejada ou aguardando revisão").into(),
        );
    }
    populate(&mut task, input)?;
    dependencies(&app, &task).await?;
    if task.cost_ceiling_micros < task.spent_micros || task.token_budget < task.used_tokens {
        return Err(
            anyhow::anyhow!("O orçamento não pode ser menor que o consumo registrado").into(),
        );
    }
    app.store.save(&task).await?;
    Ok(Json(task))
}

pub(super) async fn detail(
    State(app): State<Shared>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let task = app.store.get(&id).await?;
    let redactor = app.redactor().await?;
    let context = task_pack(
        &app.root,
        &task,
        Config::load(&app.root)?.policy.context_bytes,
        &redactor,
    )
    .map_err(|e| e.to_string());
    let mut value = json!({
        "task": task,
        "events": app.store.events(&id).await?,
        "context": context.as_ref().ok(),
        "context_error": context.err(),
    });
    redactor.redact_json(&mut value);
    Ok(Json(value))
}

pub(super) async fn runs(
    State(app): State<Shared>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let history = wave_core::contracts::run_history(&app.store, &id).await?;
    let mut value = serde_json::to_value(history)?;
    app.redactor().await?.redact_json(&mut value);
    Ok(Json(value))
}

#[derive(Deserialize)]
pub(super) struct PageQuery {
    after: Option<u64>,
    limit: Option<u32>,
}

pub(super) async fn turns(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Query(query): Query<PageQuery>,
) -> ApiResult<Json<Value>> {
    let page = wave_core::sessions::SessionService::new(app.store.clone())
        .turns(&id, query.after, query.limit.unwrap_or(50))
        .await?;
    let mut value = serde_json::to_value(page)?;
    app.redactor().await?.redact_json(&mut value);
    Ok(Json(value))
}

pub(super) async fn spawn(app: &Shared, id: &str) -> Result<()> {
    anyhow::ensure!(!app.is_stopping(), "O WaveOS está encerrando");
    anyhow::ensure!(
        !app.terminal_active
            .load(std::sync::atomic::Ordering::Acquire),
        super::conflict(
            "Um comando manual está em execução; aguarde ou interrompa antes de iniciar um agente"
        )
    );
    validate_id(id)?;
    let mut runs = app.runs.lock().await;
    anyhow::ensure!(
        runs.get(id).is_none_or(|job| job.is_finished()),
        super::conflict("Esta tarefa já está em execução")
    );
    anyhow::ensure!(
        app.store.get(id).await?.state == TaskState::Planned,
        super::conflict("A tarefa precisa estar planejada para executar")
    );
    let admission = files::writer_lock(app, Some(id)).await?;
    drop(admission);
    let permit = app
        .capacity
        .clone()
        .try_acquire_owned()
        .map_err(|_| super::conflict("Limite de oito execuções simultâneas atingido"))?;
    let engine = Engine::new(
        app.root.clone(),
        Config::load(&app.root)?,
        app.store.clone(),
    );
    let id_owned = id.to_owned();
    let redactor = app.redactor().await?;
    let state = app.clone();
    let job = tokio::spawn(async move {
        let _permit = permit;
        if let Err(error) = engine.run(&id_owned).await {
            let message = redactor.redact(&error.to_string());
            if let Err(failure) = state
                .store
                .record(&id_owned, "execution_error", &message)
                .await
            {
                eprintln!(
                    "WaveOS: falha ao registrar o erro de {id_owned}: {}",
                    redactor.redact(&failure.to_string())
                );
            }
        }
        if let Err(failure) = wave_core::project::export_tasks(&state.root, &state.store).await {
            eprintln!(
                "WaveOS: falha ao exportar tarefas: {}",
                redactor.redact(&failure.to_string())
            );
        }
    });
    runs.retain(|_, job| !job.is_finished());
    runs.insert(id.to_owned(), job);
    Ok(())
}

pub(super) async fn run(
    State(app): State<Shared>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    spawn(&app, &id).await?;
    Ok(Json(json!({"accepted":id})))
}

#[derive(Deserialize)]
pub(super) struct Approval {
    permission: Option<String>,
    #[serde(default)]
    extra_micros: u64,
    #[serde(default)]
    extra_tokens: u64,
}
pub(super) async fn approve(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Json(input): Json<Approval>,
) -> ApiResult<Json<Value>> {
    Engine::new(
        app.root.clone(),
        Config::load(&app.root)?,
        app.store.clone(),
    )
    .approve(
        &id,
        input.permission,
        input.extra_micros,
        input.extra_tokens,
    )
    .await?;
    Ok(Json(json!({"ok":true})))
}

pub(super) async fn cancel(
    State(app): State<Shared>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    crate::cancel(&app.root, &app.store, &id).await?;
    Ok(Json(json!({"ok":true})))
}
pub(super) async fn recover(State(app): State<Shared>) -> ApiResult<Json<Value>> {
    let count = Engine::new(
        app.root.clone(),
        Config::load(&app.root)?,
        app.store.clone(),
    )
    .recover()
    .await?;
    Ok(Json(json!({"recovered":count})))
}

pub(super) async fn remove(
    State(app): State<Shared>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    archive(&app, &id, true).await?;
    Ok(Json(json!({"ok":true})))
}

pub(super) async fn restore(
    State(app): State<Shared>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    archive(&app, &id, false).await?;
    Ok(Json(json!({"ok":true})))
}

async fn archive(app: &Shared, id: &str, archived: bool) -> Result<()> {
    validate_id(id)?;
    let _lock = Lock::acquire(&app.root.join(format!(".waveos/locks/task-{id}.lock")))?;
    let mut task = app.store.get(id).await?;
    anyhow::ensure!(
        matches!(task.state, TaskState::Done | TaskState::Canceled),
        "Somente tarefas concluídas ou canceladas podem ser arquivadas"
    );
    task.archived = archived;
    app.store.save(&task).await?;
    wave_core::project::export_tasks(&app.root, &app.store).await?;
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MessageInput {
    text: String,
    run: Option<bool>,
}

pub(super) async fn message(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Json(input): Json<MessageInput>,
) -> ApiResult<Json<Task>> {
    validate_id(&id)?;
    let text = input.text.trim();
    if text.is_empty() {
        return Err(anyhow::anyhow!("Digite uma mensagem antes de enviar").into());
    }
    let task = {
        let _lock = Lock::acquire(&app.root.join(format!(".waveos/locks/task-{id}.lock")))?;
        let mut task = app.store.get(&id).await?;
        if task.state.active() {
            return Err(conflict(
                "Aguarde a execução atual terminar ou interrompa antes de enviar uma nova instrução",
            )
            .into());
        }
        if task.state == TaskState::Canceled {
            return Err(
                conflict("Não é possível enviar mensagens para uma tarefa cancelada").into(),
            );
        }
        task.prompt = format!("{}\n\n---\nFollow-up:\n{}", task.prompt.trim_end(), text);
        task.state = TaskState::Planned;
        task.reason = None;
        task.permission_pending = None;
        app.store.save(&task).await?;
        app.store.record(&id, "user_message", &text).await?;
        wave_core::project::export_tasks(&app.root, &app.store).await?;
        task
    };
    app.notify_change();
    if input.run.unwrap_or(true) {
        spawn(&app, &id).await?;
    }
    Ok(Json(task))
}
