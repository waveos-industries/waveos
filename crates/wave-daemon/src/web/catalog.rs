use super::*;
use axum::extract::Path;
use serde::{Deserialize, Serialize};
use wave_core::{
    config::Model,
    domain::{State as TaskState, Task, Tier},
    planning::{self, Plan},
    store::validate_id,
    workspace::Lock,
};

pub(super) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|time| time.as_secs())
        .unwrap_or(0)
}
pub(super) fn now_nanos() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|time| time.as_nanos())
        .unwrap_or(0)
}

async fn save_config(app: &Shared, config: &Config) -> Result<()> {
    config.validate()?;
    anyhow::ensure!(
        !app.store.any_active().await?,
        super::conflict("Aguarde as tarefas antes de mudar a configuração")
    );
    let _lock = Lock::acquire(&app.root.join(".waveos/locks/config.lock"))?;
    let temporary = app.root.join(".waveos/config.tmp");
    tokio::fs::write(&temporary, toml::to_string_pretty(config)?).await?;
    tokio::fs::rename(temporary, app.root.join("waveos.toml")).await?;
    app.notify_change();
    Ok(())
}
pub(super) async fn config(
    State(app): State<Shared>,
    Json(config): Json<Config>,
) -> ApiResult<Json<Value>> {
    save_config(&app, &config).await?;
    Ok(Json(json!({"ok":true})))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Agent {
    id: String,
    name: String,
    description: String,
    tier: Tier,
    model: Model,
}
pub(super) async fn agent(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Json(mut input): Json<Agent>,
) -> ApiResult<Json<Value>> {
    validate_id(&id)?;
    input.id = id.clone();
    if input.name.trim().is_empty() {
        return Err(anyhow::anyhow!("Informe o nome do agente").into());
    }
    let mut config = Config::load(&app.root)?;
    config.models.deep = input.model.clone();
    config.validate()?;
    if id == "fast" || id == "deep" {
        let mut config = Config::load(&app.root)?;
        if id == "fast" {
            config.models.fast = input.model;
        } else {
            config.models.deep = input.model;
        }
        save_config(&app, &config).await?;
    } else {
        app.store
            .put_document("agents", &id, &serde_json::to_value(input)?)
            .await?;
    }
    Ok(Json(json!({"ok":true})))
}
pub(super) async fn delete_agent(
    State(app): State<Shared>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    if id == "fast" || id == "deep" {
        return Err(anyhow::anyhow!("Os dois tiers padrão fazem parte do roteamento").into());
    }
    if app.store.list().await?.iter().any(|task| {
        task.agent.as_deref() == Some(&id)
            && !matches!(task.state, TaskState::Done | TaskState::Canceled)
    }) {
        return Err(anyhow::anyhow!("Este agente está associado a tarefas abertas").into());
    }
    app.store.delete_document("agents", &id).await?;
    Ok(Json(json!({"ok":true})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Planning {
    objective: Option<String>,
    plan: Option<Plan>,
}
pub(super) async fn plan(
    State(app): State<Shared>,
    Json(input): Json<Planning>,
) -> ApiResult<Json<Value>> {
    let operation = async {
        let config = Config::load(&app.root)?;
        let plan = if let Some(plan) = input.plan {
            plan
        } else {
            planning::generate(
                &app.root,
                &app.store,
                &config,
                input.objective.as_deref().unwrap_or_default(),
            )
            .await?
        };
        planning::import(&app.root, &app.store, &config, &plan).await?;
        Ok(Json(json!({"ok":true,"tasks":plan.tasks.len()})))
    };
    tokio::select! {
        result = operation => result,
        _ = app.stopped() => {
            Err(anyhow::anyhow!("Planejamento interrompido pelo encerramento do WaveOS").into())
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Schedule {
    id: String,
    title: String,
    task_id: String,
    interval_secs: u64,
    enabled: bool,
    max_runs: u32,
    remaining_micros: u64,
    #[serde(default)]
    runs: u32,
    #[serde(default)]
    next_run: u64,
    #[serde(default)]
    last_error: Option<String>,
}
pub(super) async fn schedule(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Json(mut input): Json<Schedule>,
) -> ApiResult<Json<Value>> {
    let _lock = Lock::acquire(&app.root.join(".waveos/locks/scheduler.lock"))?;
    validate_id(&id)?;
    input.id = id.clone();
    if input.title.trim().is_empty()
        || !(60..=86400).contains(&input.interval_secs)
        || input.max_runs == 0
        || input.max_runs > 1000
    {
        return Err(anyhow::anyhow!(
            "Defina título, intervalo de 60 a 86400 segundos e limite de 1 a 1000 execuções"
        )
        .into());
    }
    let template = app.store.get(&input.task_id).await?;
    if template.verify.is_empty() {
        return Err(anyhow::anyhow!("A tarefa modelo precisa de verificação").into());
    }
    if let Some(previous) = app.store.document("schedules", &id).await? {
        let old: Schedule = serde_json::from_value(previous)?;
        input.runs = old.runs;
    }
    input.next_run = now().saturating_add(input.interval_secs);
    input.last_error = None;
    app.store
        .put_document("schedules", &id, &serde_json::to_value(input)?)
        .await?;
    Ok(Json(json!({"ok":true})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Toggle {
    enabled: bool,
}

pub(super) async fn toggle_schedule(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Json(input): Json<Toggle>,
) -> ApiResult<Json<Value>> {
    let _lock = Lock::acquire(&app.root.join(".waveos/locks/scheduler.lock"))?;
    let value = app
        .store
        .document("schedules", &id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("Automação não encontrada"))?;
    let mut schedule: Schedule = serde_json::from_value(value)?;
    schedule.enabled = input.enabled;
    schedule.next_run = now().saturating_add(schedule.interval_secs);
    app.store
        .put_document("schedules", &id, &serde_json::to_value(schedule)?)
        .await?;
    Ok(Json(json!({"ok":true})))
}

pub(super) async fn delete_schedule(
    State(app): State<Shared>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    app.store.delete_document("schedules", &id).await?;
    Ok(Json(json!({"ok":true})))
}

pub(super) async fn scheduler(app: Shared) {
    let mut ticker = tokio::time::interval(Duration::from_secs(1));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = app.stopped() => break,
            _ = ticker.tick() => {}
        }
        if let Err(error) = tick(&app).await {
            eprintln!("WaveOS: falha no agendador: {}", app.describe(&error).await);
        }
    }
}

async fn tick(app: &Shared) -> Result<()> {
    if app.is_stopping() {
        return Ok(());
    }
    let Ok(_lock) = Lock::acquire(&app.root.join(".waveos/locks/scheduler.lock")) else {
        return Ok(());
    };
    for (key, payload) in app.store.keyed_documents("schedules").await? {
        let schedule = match serde_json::from_str::<Schedule>(&payload) {
            Ok(schedule) => schedule,
            Err(error) => {
                disable_corrupt(app, &key, &payload, &error.to_string()).await?;
                continue;
            }
        };
        if !schedule.enabled || schedule.next_run > now() {
            continue;
        }
        let interval = schedule.interval_secs;
        if let Err(error) = run_schedule(app, schedule).await {
            record_failure(app, &key, interval, &error).await?;
        }
    }
    Ok(())
}

async fn run_schedule(app: &Shared, mut schedule: Schedule) -> Result<()> {
    let template = app.store.get(&schedule.task_id).await?;
    if schedule.runs >= schedule.max_runs
        || schedule.remaining_micros < template.cost_ceiling_micros
    {
        schedule.enabled = false;
        schedule.last_error = Some("Limite de execuções ou orçamento atingido".into());
    } else {
        let mut task = Task::new(
            format!("AUTO-{}", now_nanos()),
            format!("{} · execução {}", schedule.title, schedule.runs + 1),
            template.cost_ceiling_micros,
            template.token_budget,
        );
        task.prompt = template.prompt;
        task.verify = template.verify;
        task.sections = template.sections;
        task.adrs = template.adrs;
        task.agent = template.agent;
        task.tier = template.tier;
        task.mode = template.mode;
        task.require_red = Some(false);
        schedule.runs += 1;
        schedule.remaining_micros -= task.cost_ceiling_micros;
        schedule.next_run = now().saturating_add(schedule.interval_secs);
        if schedule.runs >= schedule.max_runs {
            schedule.enabled = false;
        }
        app.store
            .put_document("schedules", &schedule.id, &serde_json::to_value(&schedule)?)
            .await?;
        app.store.insert(&task).await?;
        if let Err(error) = tasks::spawn(app, &task.id).await {
            schedule.runs = schedule.runs.saturating_sub(1);
            schedule.remaining_micros = schedule
                .remaining_micros
                .saturating_add(task.cost_ceiling_micros);
            schedule.enabled = true;
            app.store.delete_task(&task.id).await?;
            schedule.last_error = Some(app.describe(&error).await);
        }
    }
    schedule.next_run = now().saturating_add(schedule.interval_secs);
    app.store
        .put_document("schedules", &schedule.id, &serde_json::to_value(&schedule)?)
        .await?;
    Ok(())
}

async fn record_failure(
    app: &Shared,
    key: &str,
    interval: u64,
    error: &anyhow::Error,
) -> Result<()> {
    let message = app.describe(error).await;
    let Some(mut value) = app.store.document("schedules", key).await? else {
        return Ok(());
    };
    value["last_error"] = json!(message);
    value["next_run"] = json!(now().saturating_add(interval));
    app.store.put_document("schedules", key, &value).await?;
    Ok(())
}

async fn disable_corrupt(app: &Shared, key: &str, payload: &str, error: &str) -> Result<()> {
    let message = format!("Automação inválida: {error}");
    let value = match serde_json::from_str::<Value>(payload) {
        Ok(Value::Object(mut object)) => {
            object.insert("enabled".into(), json!(false));
            object.insert("last_error".into(), json!(message));
            Value::Object(object)
        }
        _ => json!({"id":key,"enabled":false,"last_error":message}),
    };
    app.store.put_document("schedules", key, &value).await?;
    Ok(())
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn schedule_releases_reserved_budget_when_execution_capacity_is_unavailable() {
        let root = tempfile::tempdir().unwrap();
        std::process::Command::new("git")
            .args(["init", "--quiet"])
            .current_dir(root.path())
            .output()
            .unwrap();
        wave_core::project::init(root.path()).await.unwrap();
        let mut app = super::super::make_app(
            root.path().to_owned(),
            4321,
            super::super::tests::SESSION.into(),
        )
        .await
        .unwrap();
        Arc::get_mut(&mut app).unwrap().capacity = Arc::new(Semaphore::new(0));
        let mut task = Task::new("TEMPLATE".into(), "fixture".into(), 100, 100);
        task.verify = vec!["true".into()];
        app.store.insert(&task).await.unwrap();
        let schedule = Schedule {
            id: "SCHEDULE".into(),
            title: "fixture".into(),
            task_id: task.id,
            interval_secs: 60,
            enabled: true,
            max_runs: 1,
            remaining_micros: 100,
            runs: 0,
            next_run: 0,
            last_error: None,
        };
        app.store
            .put_document(
                "schedules",
                "SCHEDULE",
                &serde_json::to_value(schedule).unwrap(),
            )
            .await
            .unwrap();
        tick(&app).await.unwrap();
        let updated: Schedule = serde_json::from_value(
            app.store
                .document("schedules", "SCHEDULE")
                .await
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(updated.remaining_micros, 100);
        assert_eq!(updated.runs, 0);
        assert!(updated.enabled);
        assert!(updated.last_error.is_some());
    }

    #[tokio::test]
    async fn broken_schedules_record_their_own_error_without_blocking_valid_ones() {
        let root = tempfile::tempdir().unwrap();
        std::process::Command::new("git")
            .args(["init", "--quiet"])
            .current_dir(root.path())
            .output()
            .unwrap();
        wave_core::project::init(root.path()).await.unwrap();
        let mut app = super::super::make_app(
            root.path().to_owned(),
            4321,
            super::super::tests::SESSION.into(),
        )
        .await
        .unwrap();
        Arc::get_mut(&mut app).unwrap().capacity = Arc::new(Semaphore::new(0));
        let mut template = Task::new("TEMPLATE".into(), "fixture".into(), 100, 100);
        template.verify = vec!["true".into()];
        app.store.insert(&template).await.unwrap();
        let schedule = |id: &str, task_id: &str| Schedule {
            id: id.into(),
            title: "fixture".into(),
            task_id: task_id.into(),
            interval_secs: 60,
            enabled: true,
            max_runs: 3,
            remaining_micros: 1000,
            runs: 0,
            next_run: 0,
            last_error: None,
        };
        app.store
            .put_document(
                "schedules",
                "A-BROKEN",
                &json!({"id":"A-BROKEN","interval_secs":"often"}),
            )
            .await
            .unwrap();
        for (id, task_id) in [("B-MISSING", "DELETED"), ("C-VALID", "TEMPLATE")] {
            app.store
                .put_document(
                    "schedules",
                    id,
                    &serde_json::to_value(schedule(id, task_id)).unwrap(),
                )
                .await
                .unwrap();
        }
        tick(&app).await.unwrap();
        let stored = |id: &'static str| {
            let app = app.clone();
            async move { app.store.document("schedules", id).await.unwrap().unwrap() }
        };
        let broken = stored("A-BROKEN").await;
        assert_eq!(broken["enabled"], false);
        assert!(broken["last_error"].as_str().unwrap().contains("inválida"));
        let missing = stored("B-MISSING").await;
        assert!(
            missing["last_error"]
                .as_str()
                .unwrap()
                .contains("Unknown task")
        );
        assert!(missing["next_run"].as_u64().unwrap() > now());
        let valid: Schedule = serde_json::from_value(stored("C-VALID").await).unwrap();
        assert!(valid.last_error.is_some());
        assert!(valid.next_run > now());
        assert_eq!(valid.remaining_micros, 1000);
    }
}
