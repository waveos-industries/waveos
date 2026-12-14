use super::*;
use axum::extract::Path;
use axum::{
    body::Bytes,
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use wave_core::automations::{AutomationService, GithubDelivery, Schedule, Target, verify_github};
use wave_core::checkins::CheckinService;
use wave_core::{
    agents::{AgentDefinition, AgentService},
    config::Model,
    domain::State as TaskState,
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
pub(super) async fn runtimes() -> Json<Value> {
    Json(json!(wave_core::runtimes::presets()))
}

pub(super) async fn runtime_auth(
    State(app): State<Shared>,
    Path(id): Path<String>,
    axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let config = Config::load(&app.root)?;
    let refresh = query.contains_key("refresh");
    let report = wave_core::runtime_auth::check_cached(&config, &id, refresh)
        .await
        .ok_or_else(|| wave_core::Error::NotFound(format!("Unknown runtime: {id}")))?;
    Ok(Json(serde_json::to_value(report)?))
}

pub(super) async fn runtime_usage(
    State(app): State<Shared>,
    Path(id): Path<String>,
    axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let config = Config::load(&app.root)?;
    let snapshot =
        wave_core::provider_usage::collect_cached(&config, &id, query.contains_key("refresh"))
            .await?;
    Ok(Json(serde_json::to_value(snapshot)?))
}

pub(super) async fn runtime_models(
    State(app): State<Shared>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let config = Config::load(&app.root)?;
    let models = wave_core::runtime_auth::discover_models(&config, &id, &app.root).await?;
    Ok(Json(serde_json::to_value(models)?))
}

pub(super) async fn config(
    State(app): State<Shared>,
    Json(config): Json<Config>,
) -> ApiResult<Json<Value>> {
    save_config(&app, &config).await?;
    Ok(Json(json!({"ok":true})))
}

pub(super) async fn agent(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Json(mut input): Json<Value>,
) -> ApiResult<Json<Value>> {
    validate_id(&id)?;
    let fields = input
        .as_object_mut()
        .ok_or_else(|| anyhow::anyhow!("Agente inválido"))?;
    let expected = fields.remove("revision").and_then(|value| value.as_u64());
    for derived in ["profile_id", "digest", "created_at"] {
        fields.remove(derived);
    }
    fields.insert("id".into(), json!(id));
    if id == "fast" || id == "deep" {
        let model: Model = serde_json::from_value(input["model"].clone())?;
        let mut config = Config::load(&app.root)?;
        if id == "fast" {
            config.models.fast = model;
        } else {
            config.models.deep = model;
        }
        save_config(&app, &config).await?;
        return Ok(Json(json!({"ok":true})));
    }
    let active = app.store.active_profile().await?.id;
    let agents = AgentService::new(app.store.clone());
    let current = agents.get(&active, &id).await?;
    if let (Some(current), Some(fields)) = (&current, input.as_object_mut()) {
        for (key, value) in serde_json::to_value(&current.definition)?
            .as_object()
            .into_iter()
            .flatten()
        {
            fields.entry(key.clone()).or_insert_with(|| value.clone());
        }
    }
    let definition: AgentDefinition =
        serde_json::from_value(input).map_err(|error| anyhow::anyhow!("{error}"))?;
    let scope = current.as_ref().map_or(active, |c| c.profile_id.clone());
    let expected = expected.or(current.map(|c| c.revision));
    let published = agents.publish(&scope, definition, expected).await?;
    Ok(Json(json!({"ok":true,"revision":published.revision})))
}

pub(super) async fn agent_detail(
    State(app): State<Shared>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let active = app.store.active_profile().await?.id;
    let agents = AgentService::new(app.store.clone());
    let current = agents
        .get(&active, &id)
        .await?
        .ok_or_else(|| wave_core::Error::NotFound(format!("Unknown agent: {id}")))?;
    let resolved = agents
        .resolve(&active, &id, &Config::load(&app.root)?)
        .await;
    let mut value = json!({
        "current": current,
        "history": agents.history(&active, &id).await?,
        "resolved": resolved.as_ref().ok(),
        "resolution_error": resolved.as_ref().err().map(ToString::to_string),
    });
    app.redactor().await?.redact_json(&mut value);
    Ok(Json(value))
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
    let active = app.store.active_profile().await?.id;
    AgentService::new(app.store.clone())
        .archive(&active, &id)
        .await?;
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

fn automations(app: &Shared) -> AutomationService {
    AutomationService::new(app.root.clone(), app.store.clone())
}

pub(super) async fn schedule(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Json(mut input): Json<Schedule>,
) -> ApiResult<Json<Value>> {
    validate_id(&id)?;
    input.id = id;
    automations(&app).upsert(input, now()).await?;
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
    automations(&app)
        .set_enabled(&id, input.enabled, now())
        .await?;
    Ok(Json(json!({"ok":true})))
}

pub(super) async fn delete_schedule(
    State(app): State<Shared>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    automations(&app).delete(&id).await?;
    Ok(Json(json!({"ok":true})))
}

pub(super) async fn schedule_history(
    State(app): State<Shared>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    validate_id(&id)?;
    let service = automations(&app);
    let mut value = json!({
        "firings": service.firings(&id).await?,
        "deliveries": service.deliveries(&id).await?,
    });
    app.redactor().await?.redact_json(&mut value);
    Ok(Json(value))
}

pub(super) async fn github_hook(
    State(app): State<Shared>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let header = |name: &str| {
        headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
    };
    let service = automations(&app);
    let secret = service
        .get(&id)
        .await
        .ok()
        .and_then(|schedule| schedule.event)
        .and_then(|event| std::env::var(event.secret_env).ok())
        .unwrap_or_default();
    let verified = verify_github(
        GithubDelivery {
            source_id: &id,
            delivery_id: header("x-github-delivery"),
            event: header("x-github-event"),
            signature: header("x-hub-signature-256"),
            body: &body,
        },
        &secret,
    );
    let Ok(event) = verified else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({"error":"Entrega não autenticada"})),
        )
            .into_response();
    };
    match service.accept(event, now()).await {
        Ok(receipt) => (StatusCode::ACCEPTED, Json(receipt)).into_response(),
        Err(error) => ApiError::from(error).into_response(),
    }
}

pub(super) async fn scheduler(host: Arc<ProjectHost>) {
    let mut ticker = tokio::time::interval(Duration::from_secs(1));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut shutdown = host.shutdown.subscribe();
    loop {
        tokio::select! {
            _ = super::until_stopped(&mut shutdown) => break,
            _ = ticker.tick() => {}
        }
        let app = host.current();
        if let Err(error) = app.store.ensure_current_schema().await {
            eprintln!("WaveOS: {error}");
            app.begin_shutdown();
            break;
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
    automations(app)
        .run_once(now(), |target| async move {
            let launched = match &target {
                Target::Task(id) => tasks::spawn(app, id).await,
                Target::Loop(id) => loops::drive(app, id).await,
            };
            match launched {
                Ok(()) => Ok(()),
                Err(error) => Err(app.describe(&error).await),
            }
        })
        .await?;
    let checkins = CheckinService::new(
        app.root.clone(),
        Config::load(&app.root)?,
        app.store.clone(),
    );
    for (instance, firing) in checkins.claim_due(now()).await? {
        if let Err(error) = instances::check_in(app, &instance, &firing).await {
            eprintln!(
                "WaveOS: falha ao iniciar a verificação de {instance}: {}",
                app.describe(&error).await
            );
        }
    }
    Ok(())
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]
mod tests {
    use super::*;
    use wave_core::automations::FiringStatus;
    use wave_core::domain::Task;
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
            loop_id: None,
            event: None,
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
        assert_eq!(updated.remaining_micros, 0);
        assert_eq!(updated.runs, 1);
        let firing = automations(&app)
            .firings("SCHEDULE")
            .await
            .unwrap()
            .remove(0);
        assert_eq!(firing.status, FiringStatus::Pending);
        assert_eq!(firing.attempts, 1);
        assert!(firing.error.is_some());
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
            loop_id: None,
            event: None,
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
        assert_eq!(valid.remaining_micros, 900);
        let firing = automations(&app)
            .firings("C-VALID")
            .await
            .unwrap()
            .remove(0);
        assert_eq!((firing.status, firing.attempts), (FiringStatus::Pending, 1));
    }
}
