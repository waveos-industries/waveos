mod catalog;
mod connections;
mod delegation;
mod extensions;
mod files;
mod instances;
mod loops;
mod marketplace;
mod me;
mod observe;
mod profiles;
mod projects;
mod pty;
mod tasks;

use anyhow::Result;
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Request, State},
    http::{StatusCode, header},
    middleware::{self, Next},
    response::{
        Html, IntoResponse, Response, Sse,
        sse::{Event, KeepAlive},
    },
    routing::{get, post, put},
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, atomic::AtomicUsize},
    time::Duration,
};
use tokio::sync::{Mutex, Notify, Semaphore, watch};
use wave_core::automations::MAX_EVENT_BYTES;
use wave_core::redaction::Redactor;
use wave_core::{ErrorKind, config::Config, engine::Engine, store::Store};

pub(super) struct ProjectHost {
    router: std::sync::RwLock<Router>,
    active: std::sync::RwLock<Shared>,
    retired: std::sync::Mutex<Vec<std::sync::Weak<App>>>,
    session: Arc<Session>,
    port: u16,
    changes: Arc<watch::Sender<u64>>,
    shutdown: Arc<watch::Sender<bool>>,
}

impl ProjectHost {
    fn new(app: Shared) -> Arc<Self> {
        let initial_router = routes(app.clone());
        let host = Arc::new(Self {
            router: std::sync::RwLock::new(initial_router),
            active: std::sync::RwLock::new(app.clone()),
            retired: std::sync::Mutex::new(Vec::new()),
            session: app.session.clone(),
            port: app.port,
            changes: app.changes.clone(),
            shutdown: app.shutdown.clone(),
        });
        let _ = app.host.set(host.clone());
        host
    }

    pub(super) fn current(&self) -> Shared {
        match self.active.read() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    fn current_router(&self) -> Router {
        match self.router.read() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    fn outer_router(self: &Arc<Self>) -> Router {
        let host = self.clone();
        Router::new().fallback(move |request: Request| {
            let host = host.clone();
            async move {
                let router = host.current_router();
                match tower::ServiceExt::oneshot(router, request).await {
                    Ok(response) => response,
                    Err(infallible) => match infallible {},
                }
            }
        })
    }

    pub(super) async fn switch_to(self: &Arc<Self>, root: PathBuf) -> Result<()> {
        let old = self.current();
        if old.root == root {
            return Ok(());
        }
        {
            let runs = old.runs.lock().await;
            if runs.values().any(|job| !job.is_finished()) {
                return Err(conflict(
                    "Aguarde ou interrompa as tarefas em execução antes de trocar de projeto",
                ));
            }
        }
        if old.terminal_busy() {
            return Err(conflict(
                "Interrompa o comando no terminal antes de trocar de projeto",
            ));
        }
        let next = make_app_with(
            root,
            self.port,
            self.session.clone(),
            self.changes.clone(),
            self.shutdown.clone(),
        )
        .await?;
        let _ = next.host.set(self.clone());
        Engine::new(
            next.root.clone(),
            Config::load(&next.root)?,
            next.store.clone(),
        )
        .recover()
        .await?;
        let next_router = routes(next.clone());
        {
            let mut active = match self.active.write() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            *active = next;
        }
        {
            let mut router = match self.router.write() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            *router = next_router;
        }
        {
            let mut retired = match self.retired.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            retired.retain(|app| app.strong_count() > 0);
            retired.push(Arc::downgrade(&old));
        }
        old.stop_monitor();
        notify(&self.changes);
        Ok(())
    }

    pub(super) async fn stop_runs(&self) {
        let current = self.current();
        current.begin_shutdown();
        let mut apps: Vec<Shared> = match self.retired.lock() {
            Ok(guard) => guard.iter().filter_map(std::sync::Weak::upgrade).collect(),
            Err(poisoned) => poisoned
                .into_inner()
                .iter()
                .filter_map(std::sync::Weak::upgrade)
                .collect(),
        };
        apps.push(current);
        for app in apps {
            let jobs: Vec<_> = app.runs.lock().await.drain().map(|(_, job)| job).collect();
            for job in jobs {
                job.abort();
                let _ = job.await;
            }
        }
    }
}

pub(super) struct App {
    root: PathBuf,
    store: Store,
    secrets: wave_core::extensions::secrets::SecretStore,
    oauth_logins: Mutex<HashMap<String, wave_core::extensions::oauth::PendingLogin>>,
    port: u16,
    runs: Mutex<HashMap<String, tokio::task::JoinHandle<()>>>,
    capacity: Arc<Semaphore>,
    pty_running: AtomicUsize,
    session: Arc<Session>,
    shutdown: Arc<watch::Sender<bool>>,
    monitor_stop: watch::Sender<bool>,
    changes: Arc<watch::Sender<u64>>,
    host: std::sync::OnceLock<Arc<ProjectHost>>,
}

pub(super) struct Session {
    token: String,
    cookie: String,
}

impl Session {
    fn new(token: String, port: u16) -> Result<Self> {
        anyhow::ensure!(
            token.len() >= 32
                && token
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
            "Web session token must be at least 32 URL-safe characters"
        );
        Ok(Self {
            token,
            cookie: format!("waveos_session_{port}"),
        })
    }

    fn matches(&self, candidate: &str) -> bool {
        wave_core::security::constant_time_eq(candidate.as_bytes(), self.token.as_bytes())
    }

    fn accepts(&self, headers: &header::HeaderMap) -> bool {
        headers
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(';'))
            .filter_map(|pair| pair.trim().split_once('='))
            .any(|(name, value)| name == self.cookie && self.matches(value))
    }

    fn set_cookie(&self) -> String {
        format!(
            "{}={}; Path=/; HttpOnly; SameSite=Lax",
            self.cookie, self.token
        )
    }
}

impl App {
    async fn redactor(&self) -> Result<Redactor> {
        Ok(Redactor::for_config(&Config::load(&self.root)?, &self.store).await?)
    }

    fn terminal_busy(&self) -> bool {
        self.pty_running.load(std::sync::atomic::Ordering::Acquire) > 0
    }

    fn is_stopping(&self) -> bool {
        *self.shutdown.borrow()
    }

    fn begin_shutdown(&self) {
        self.shutdown.send_replace(true);
        self.monitor_stop.send_replace(true);
    }

    fn stop_monitor(&self) {
        self.monitor_stop.send_replace(true);
    }

    fn active_shared(self: &Shared) -> Shared {
        match self.host.get() {
            Some(host) => host.current(),
            None => self.clone(),
        }
    }

    pub(super) async fn stopped(&self) {
        let mut shutdown = self.shutdown.subscribe();
        if !until_stopped(&mut shutdown).await {
            std::future::pending::<()>().await;
        }
    }

    fn notify_change(&self) {
        notify(&self.changes);
    }

    async fn describe(&self, error: &anyhow::Error) -> String {
        match self.redactor().await {
            Ok(redactor) => redactor.redact(&format!("{error:#}")),
            Err(_) => "Não foi possível carregar a política de proteção de credenciais".into(),
        }
    }
}

type Shared = Arc<App>;
pub(super) struct ApiError {
    status: StatusCode,
    message: String,
}
pub(super) type ApiResult<T> = std::result::Result<T, ApiError>;
impl<E: Into<anyhow::Error>> From<E> for ApiError {
    fn from(error: E) -> Self {
        let error = error.into();
        Self {
            status: status_for(&error),
            message: format!("{error:#}"),
        }
    }
}
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({"error":self.message}))).into_response()
    }
}

pub(super) fn conflict(message: &str) -> anyhow::Error {
    wave_core::Error::Conflict(message.to_owned()).into()
}

fn status_for(error: &anyhow::Error) -> StatusCode {
    for cause in error.chain() {
        if let Some(error) = cause.downcast_ref::<wave_core::Error>() {
            return match error.kind() {
                ErrorKind::Invalid => StatusCode::BAD_REQUEST,
                ErrorKind::NotFound => StatusCode::NOT_FOUND,
                ErrorKind::Conflict => StatusCode::CONFLICT,
                ErrorKind::Internal => StatusCode::INTERNAL_SERVER_ERROR,
            };
        }
        if let Some(io) = cause.downcast_ref::<std::io::Error>() {
            return match io.kind() {
                std::io::ErrorKind::NotFound => StatusCode::NOT_FOUND,
                _ => StatusCode::INTERNAL_SERVER_ERROR,
            };
        }
        if cause.is::<serde_json::Error>()
            || cause.is::<toml::de::Error>()
            || cause.is::<toml::ser::Error>()
        {
            return StatusCode::INTERNAL_SERVER_ERROR;
        }
    }
    StatusCode::BAD_REQUEST
}

async fn make_app(root: PathBuf, port: u16, token: String) -> Result<Shared> {
    let session = Arc::new(Session::new(token, port)?);
    let changes = Arc::new(watch::channel(0).0);
    let shutdown = Arc::new(watch::channel(false).0);
    make_app_with(root, port, session, changes, shutdown).await
}

async fn make_app_with(
    root: PathBuf,
    port: u16,
    session: Arc<Session>,
    changes: Arc<watch::Sender<u64>>,
    shutdown: Arc<watch::Sender<bool>>,
) -> Result<Shared> {
    let root = root.canonicalize()?;
    Config::load(&root)?;
    let secrets = wave_core::extensions::secrets::SecretStore::system(&root);
    let (monitor_stop, monitor_rx) = watch::channel(false);
    let app = Arc::new(App {
        store: Store::open(&root).await?,
        secrets,
        oauth_logins: Mutex::new(HashMap::new()),
        root,
        port,
        runs: Mutex::new(HashMap::new()),
        capacity: Arc::new(Semaphore::new(8)),
        pty_running: AtomicUsize::new(0),
        session,
        shutdown,
        monitor_stop,
        changes,
        host: std::sync::OnceLock::new(),
    });
    tokio::spawn(monitor_changes(
        app.store.clone(),
        app.root.clone(),
        app.changes.clone(),
        monitor_rx,
    ));
    Ok(app)
}

const MARKETPLACE_RETRY: Duration = Duration::from_secs(60);

async fn keep_marketplace_fresh(host: Arc<ProjectHost>) {
    let mut ticker = tokio::time::interval(EXTERNAL_CHANGE_POLL);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut checked: Option<(PathBuf, tokio::time::Instant)> = None;
    loop {
        ticker.tick().await;
        let app = host.current();
        if checked
            .as_ref()
            .is_some_and(|(root, at)| *root == app.root && at.elapsed() < MARKETPLACE_RETRY)
        {
            continue;
        }
        if let Err(error) = app.store.refresh_stale_marketplace().await {
            eprintln!(
                "WaveOS: falha ao atualizar o marketplace: {}",
                app.describe(&error.into()).await
            );
        }
        checked = Some((app.root.clone(), tokio::time::Instant::now()));
    }
}

const EXTERNAL_CHANGE_POLL: Duration = Duration::from_secs(2);
const SNAPSHOT_DEBOUNCE: Duration = Duration::from_millis(100);

async fn until_stopped(shutdown: &mut watch::Receiver<bool>) -> bool {
    shutdown.wait_for(|stopping| *stopping).await.is_ok()
}

fn notify(changes: &watch::Sender<u64>) {
    changes.send_modify(|version| *version = version.wrapping_add(1));
}

async fn config_stamp(root: &std::path::Path) -> Option<(std::time::SystemTime, u64)> {
    let metadata = tokio::fs::metadata(root.join("waveos.toml")).await.ok()?;
    Some((metadata.modified().ok()?, metadata.len()))
}

async fn monitor_changes(
    store: Store,
    root: PathBuf,
    changes: Arc<watch::Sender<u64>>,
    mut shutdown: watch::Receiver<bool>,
) {
    let mut writes = store.subscribe();
    let mut probe = match store.change_probe().await {
        Ok(probe) => Some(probe),
        Err(error) => {
            eprintln!("WaveOS: monitor de mudanças externas indisponível: {error}");
            None
        }
    };
    let mut version = match probe.as_mut() {
        Some(probe) => probe.version().await.ok(),
        None => None,
    };
    let mut config = config_stamp(&root).await;
    let mut ticker = tokio::time::interval(EXTERNAL_CHANGE_POLL);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = until_stopped(&mut shutdown) => break,
            changed = writes.changed() => {
                if changed.is_err() {
                    break;
                }
                notify(&changes);
            }
            _ = ticker.tick() => {
                let mut dirty = false;
                if let Some(active) = probe.as_mut() {
                    match active.version().await {
                        Ok(current) if Some(current) != version => {
                            version = Some(current);
                            dirty = true;
                        }
                        Ok(_) => {}
                        Err(error) => {
                            eprintln!("WaveOS: falha ao verificar mudanças externas: {error}");
                            probe = None;
                        }
                    }
                }
                let current = config_stamp(&root).await;
                if current != config {
                    config = current;
                    dirty = true;
                }
                if dirty {
                    notify(&changes);
                }
            }
        }
    }
    if let Some(probe) = probe
        && let Err(error) = probe.close().await
    {
        eprintln!("WaveOS: falha ao fechar o monitor de mudanças: {error}");
    }
}

pub async fn application(root: PathBuf, port: u16, token: String) -> Result<Router> {
    let host = ProjectHost::new(make_app(root, port, token).await?);
    Ok(host.outer_router())
}

fn routes(app: Shared) -> Router {
    Router::new()
        .route(
            "/",
            get(|| async { Html(include_str!("../../assets/index.html")) }),
        )
        .route(
            "/app.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("../../assets/app.js"),
                )
            }),
        )
        .route(
            "/app.css",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
                    include_str!("../../assets/app.css"),
                )
            }),
        )
        .route(
            "/fonts/{file}",
            get(|Path(file): Path<String>| async move {
                let bytes: &'static [u8] = match file.as_str() {
                    "schibsted-grotesk.woff2" => {
                        include_bytes!("../../assets/fonts/schibsted-grotesk.woff2")
                    }
                    "spline-sans-mono.woff2" => {
                        include_bytes!("../../assets/fonts/spline-sans-mono.woff2")
                    }
                    _ => return StatusCode::NOT_FOUND.into_response(),
                };
                ([(header::CONTENT_TYPE, "font/woff2")], bytes).into_response()
            }),
        )
        .route("/api/snapshot", get(snapshot))
        .route("/api/activity", get(tasks::activity))
        .route("/api/spend", get(tasks::spend))
        .route("/api/events", get(events))
        .route("/api/overview", get(observe::overview))
        .route("/api/domain-events", get(observe::page))
        .route("/api/domain-events/stream", get(observe::stream))
        .route("/api/tasks", post(tasks::create))
        .route(
            "/api/tasks/{id}",
            get(tasks::detail).put(tasks::update).delete(tasks::remove),
        )
        .route("/api/tasks/{id}/run", post(tasks::run))
        .route("/api/tasks/{id}/runs", get(tasks::runs))
        .route("/api/sessions/{id}/turns", get(tasks::turns))
        .route("/api/tasks/{id}/restore", post(tasks::restore))
        .route("/api/tasks/{id}/approve", post(tasks::approve))
        .route("/api/tasks/{id}/cancel", post(tasks::cancel))
        .route("/api/tasks/{id}/message", post(tasks::message))
        .route("/api/tasks/{id}/fork", post(tasks::fork))
        .route("/api/tasks/{id}/rewind", post(tasks::rewind))
        .route("/api/tasks/{id}/park", post(tasks::park))
        .route("/api/worktrees/{id}/commit", post(files::commit_worktree))
        .route(
            "/api/worktrees/{id}",
            axum::routing::delete(files::remove_worktree),
        )
        .route("/api/runtimes", get(catalog::runtimes))
        .route("/api/runtimes/{id}/auth", get(catalog::runtime_auth))
        .route("/api/runtimes/{id}/models", get(catalog::runtime_models))
        .route("/api/runtimes/{id}/usage", get(catalog::runtime_usage))
        .route("/api/config", put(catalog::config))
        .route(
            "/api/agents/{id}",
            get(catalog::agent_detail)
                .put(catalog::agent)
                .delete(catalog::delete_agent),
        )
        .route("/api/plans", post(catalog::plan))
        .route("/api/recover", post(tasks::recover))
        .route(
            "/api/runs/{id}/children",
            get(delegation::join).post(delegation::spawn),
        )
        .route("/api/runs/{id}/children/cancel", post(delegation::cancel))
        .route("/api/delegations", get(delegation::links))
        .route("/api/sessions/{id}/handoff", post(delegation::prepare))
        .route("/api/handoffs/{id}/confirm", post(delegation::confirm))
        .route("/api/instances", get(instances::list).put(instances::put))
        .route("/api/instances/{id}", get(instances::detail))
        .route("/api/instances/{id}/enabled", post(instances::set_enabled))
        .route("/api/instances/{id}/check", post(instances::check))
        .route("/api/proposals/{id}/approve", post(instances::approve))
        .route("/api/proposals/{id}/reject", post(instances::reject))
        .route(
            "/api/memory",
            get(instances::notes).put(instances::put_note),
        )
        .route(
            "/api/memory/{id}",
            get(instances::note_history).delete(instances::delete_note),
        )
        .route("/api/loops", get(loops::list).post(loops::publish))
        .route("/api/loops/{id}/start", post(loops::start))
        .route("/api/loop-runs/{id}", get(loops::detail))
        .route("/api/loop-runs/{id}/decide", post(loops::decide))
        .route("/api/loop-runs/{id}/resume", post(loops::resume))
        .route("/api/loop-runs/{id}/cancel", post(loops::cancel))
        .route(
            "/api/connections",
            get(connections::list).post(connections::bind),
        )
        .route(
            "/api/connections/{id}",
            get(connections::inspect).delete(connections::disconnect),
        )
        .route("/api/profiles", get(profiles::list).post(profiles::create))
        .route("/api/me", get(me::show).put(me::save))
        .route("/api/me/suggestion", get(me::suggestion))
        .route("/api/projects", get(projects::list).post(projects::import))
        .route("/api/projects/{id}/activate", post(projects::activate))
        .route(
            "/api/projects/{id}",
            axum::routing::delete(projects::remove),
        )
        .route(
            "/api/profiles/{id}",
            put(profiles::rename).delete(profiles::remove),
        )
        .route("/api/profiles/{id}/activate", post(profiles::activate))
        .route(
            "/api/extensions",
            get(extensions::list).post(extensions::install),
        )
        .route("/api/extensions/preview-install", post(extensions::preview))
        .route("/api/extensions/update", post(extensions::batch_update))
        .route(
            "/api/extensions/{name}",
            put(extensions::update).delete(extensions::remove),
        )
        .route(
            "/api/extensions/{name}/enablement",
            put(extensions::enablement),
        )
        .route(
            "/api/extensions/{name}/inputs/{input_id}",
            put(extensions::set_input).delete(extensions::delete_input),
        )
        .route(
            "/api/extensions/{name}/secrets/{input_id}",
            put(extensions::set_secret).delete(extensions::delete_secret),
        )
        .route(
            "/api/extensions/{name}/test",
            post(extensions::test_connection),
        )
        .route(
            "/api/extensions/{name}/oauth/status",
            get(extensions::oauth_status),
        )
        .route(
            "/api/extensions/{name}/oauth/{server}/start",
            post(extensions::oauth_start),
        )
        .route(
            "/api/extensions/{name}/oauth/{server}",
            axum::routing::delete(extensions::oauth_disconnect),
        )
        .route("/api/oauth/callback", get(extensions::oauth_callback))
        .route("/api/mcp/runtime", get(extensions::runtime_mcp))
        .route(
            "/api/mcp/runtime/import",
            post(extensions::import_runtime_mcp),
        )
        .route("/api/marketplace", get(marketplace::browse))
        .route("/api/marketplace/sections", get(marketplace::sections))
        .route("/api/marketplace/icons/{file}", get(marketplace::icon))
        .route(
            "/api/marketplace/entries/{source}/{entry_id}",
            get(marketplace::entry),
        )
        .route("/api/marketplace/refresh", post(marketplace::refresh))
        .route(
            "/api/marketplace/sources",
            get(marketplace::list_sources).post(marketplace::add_source),
        )
        .route(
            "/api/marketplace/sources/{name}",
            axum::routing::patch(marketplace::toggle_source).delete(marketplace::remove_source),
        )
        .route(
            "/api/marketplace/sources/{name}/refresh",
            post(marketplace::refresh_source),
        )
        .route("/api/files", get(files::list))
        .route("/api/file", get(files::read).put(files::write))
        .route("/api/diff", get(files::diff))
        .route("/api/terminal/pty", get(pty::open))
        .route("/api/schedules/{id}/toggle", post(catalog::toggle_schedule))
        .route(
            "/api/schedules/{id}/history",
            get(catalog::schedule_history),
        )
        .route(
            "/api/hooks/github/{id}",
            post(catalog::github_hook).layer(DefaultBodyLimit::max(MAX_EVENT_BYTES)),
        )
        .route(
            "/api/schedules/{id}",
            put(catalog::schedule).delete(catalog::delete_schedule),
        )
        .layer(DefaultBodyLimit::max(2_000_000))
        .layer(middleware::from_fn_with_state(app.clone(), guard))
        .with_state(app)
}

enum Admission {
    Proceed,
    Respond(Response),
}

fn admit(app: &App, request: &Request) -> Admission {
    if app.is_stopping() {
        return Admission::Respond(
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({"error":"WaveOS está encerrando"})),
            )
                .into_response(),
        );
    }
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let allowed =
        host == format!("127.0.0.1:{}", app.port) || host == format!("localhost:{}", app.port);
    if !allowed {
        return Admission::Respond(forbidden());
    }
    let path = request.uri().path();
    let signed_event = *request.method() == axum::http::Method::POST
        && path.starts_with("/api/hooks/github/")
        && !request.headers().contains_key(header::ORIGIN);
    if signed_event {
        return Admission::Proceed;
    }
    if path == "/"
        && let Some(candidate) = request.uri().query().and_then(bootstrap_token)
    {
        return Admission::Respond(bootstrap(&app.session, candidate));
    }
    if !app.session.accepts(request.headers()) {
        return Admission::Respond(unauthorized(path.starts_with("/api/")));
    }
    let mutation = !matches!(
        *request.method(),
        axum::http::Method::GET | axum::http::Method::HEAD
    );
    let origin = request
        .headers()
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok());
    let safe_origin = origin.is_none_or(|value| value == format!("http://{host}"));
    let marked = request
        .headers()
        .get("x-waveos-client")
        .is_some_and(|v| v == "web");
    if mutation && (!safe_origin || !marked) {
        return Admission::Respond(forbidden());
    }
    Admission::Proceed
}

fn bootstrap_token(query: &str) -> Option<&str> {
    query.split('&').find_map(|pair| pair.strip_prefix("auth="))
}

fn bootstrap(session: &Session, candidate: &str) -> Response {
    if !session.matches(candidate) {
        return unauthorized(false);
    }
    let mut response = StatusCode::SEE_OTHER.into_response();
    response
        .headers_mut()
        .insert(header::LOCATION, header::HeaderValue::from_static("/"));
    match header::HeaderValue::from_str(&session.set_cookie()) {
        Ok(cookie) => {
            response.headers_mut().insert(header::SET_COOKIE, cookie);
            response
        }
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error":"Não foi possível iniciar a sessão"})),
        )
            .into_response(),
    }
}

fn forbidden() -> Response {
    (
        StatusCode::FORBIDDEN,
        Json(json!({"error":"Acesso local de mesma origem necessário"})),
    )
        .into_response()
}

fn unauthorized(api: bool) -> Response {
    const MESSAGE: &str =
        "Sessão do WaveOS ausente ou inválida. Abra o endereço exibido pelo comando wave ui.";
    if api {
        (StatusCode::UNAUTHORIZED, Json(json!({"error":MESSAGE}))).into_response()
    } else {
        (
            StatusCode::UNAUTHORIZED,
            Html(format!(
                "<!doctype html><html lang=\"pt-BR\"><head><meta charset=\"utf-8\"><title>WaveOS</title></head><body><p>{MESSAGE}</p></body></html>"
            )),
        )
            .into_response()
    }
}

async fn guard(State(app): State<Shared>, request: Request, next: Next) -> Response {
    let mut response = match admit(&app, &request) {
        Admission::Respond(response) => response,
        Admission::Proceed => {
            let api = request.uri().path().starts_with("/api/");
            let response = next.run(request).await;
            if api && (response.status().is_client_error() || response.status().is_server_error()) {
                redact_error_response(&app, response).await
            } else {
                response
            }
        }
    };
    let headers = response.headers_mut();
    headers.insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        header::HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        header::HeaderValue::from_static(
            "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
             img-src 'self' data: https://raw.githubusercontent.com; connect-src 'self'; frame-ancestors 'none'; \
             base-uri 'none'; form-action 'self'",
        ),
    );
    response
}

async fn redact_error_response(app: &App, response: Response) -> Response {
    let (mut parts, body) = response.into_parts();
    let bytes = axum::body::to_bytes(body, 2_000_000).await;
    let body = match (app.redactor().await, bytes) {
        (Ok(redactor), Ok(bytes)) => match serde_json::from_slice::<Value>(&bytes) {
            Ok(mut value) => {
                redactor.redact_json(&mut value);
                value.to_string()
            }
            Err(_) => redactor.redact(&String::from_utf8_lossy(&bytes)),
        },
        (Err(_), _) => {
            parts.status = StatusCode::INTERNAL_SERVER_ERROR;
            json!({"error":"Não foi possível carregar a política de proteção de credenciais"})
                .to_string()
        }
        (_, Err(_)) => json!({"error":"Não foi possível ler a resposta de erro"}).to_string(),
    };
    parts.headers.remove(header::CONTENT_LENGTH);
    Response::from_parts(parts, axum::body::Body::from(body))
}

async fn snapshot(State(app): State<Shared>) -> ApiResult<Json<Value>> {
    Ok(Json(snapshot_value(&app).await?))
}
async fn snapshot_value(app: &Shared) -> Result<Value> {
    let config = Config::load(&app.root)?;
    let schedules = app.store.documents("schedules").await?;
    let profiles = app.store.profiles().await?;
    let active_profile = app.store.active_profile().await?;
    let agents = wave_core::agents::AgentService::new(app.store.clone())
        .list(&active_profile.id)
        .await?;
    let extensions =
        wave_core::extensions::lifecycle::list_views(&app.store, &active_profile.id).await?;
    let marketplace_sources = app.store.marketplace_sources().await?;
    let redactor = Redactor::for_config(&config, &app.store).await?;
    let mut value = json!({"version":env!("CARGO_PKG_VERSION"),"project":{"name":app.root.file_name().and_then(|s|s.to_str()).unwrap_or("Projeto"),"path":app.root},"tasks":app.store.list().await?,"config":config,"agents":agents,"schedules":schedules,"profiles":profiles,"active_profile":active_profile.id,"extensions":extensions,"marketplace_sources":marketplace_sources});
    redactor.redact_json(&mut value);
    Ok(value)
}

struct EventFeed {
    app: Shared,
    changes: watch::Receiver<u64>,
    shutdown: watch::Receiver<bool>,
    last: Option<String>,
    first: bool,
}

impl EventFeed {
    async fn changed(&mut self) -> bool {
        tokio::select! {
            _ = until_stopped(&mut self.shutdown) => return false,
            changed = self.changes.changed() => if changed.is_err() {
                return false;
            },
        }
        tokio::select! {
            _ = until_stopped(&mut self.shutdown) => false,
            _ = tokio::time::sleep(SNAPSHOT_DEBOUNCE) => true,
        }
    }

    async fn next(mut self) -> Option<(Event, Self)> {
        loop {
            if !std::mem::take(&mut self.first) && !self.changed().await {
                return None;
            }
            if self.app.is_stopping() {
                return None;
            }
            self.changes.borrow_and_update();
            let current = self.app.active_shared();
            match snapshot_value(&current).await {
                Ok(value) => {
                    let data = value.to_string();
                    if self.last.as_deref() == Some(data.as_str()) {
                        continue;
                    }
                    self.last = Some(data.clone());
                    return Some((Event::default().event("snapshot").data(data), self));
                }
                Err(error) => {
                    self.last = None;
                    let message = current.describe(&error).await;
                    return Some((Event::default().event("problem").data(message), self));
                }
            }
        }
    }
}

async fn events(
    State(app): State<Shared>,
) -> Sse<impl futures::Stream<Item = std::result::Result<Event, std::convert::Infallible>>> {
    let feed = EventFeed {
        changes: app.changes.subscribe(),
        shutdown: app.shutdown.subscribe(),
        app,
        last: None,
        first: true,
    };
    let stream = futures::stream::unfold(feed, |feed| async move {
        feed.next().await.map(|(event, feed)| (Ok(event), feed))
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}

struct PrivateFile(PathBuf);

impl PrivateFile {
    fn create(path: PathBuf, contents: &str) -> Result<Self> {
        use std::{io::Write, os::unix::fs::OpenOptionsExt};
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)?;
        file.write_all(contents.as_bytes())?;
        Ok(Self(path))
    }
}

impl Drop for PrivateFile {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_file(&self.0)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            eprintln!(
                "WaveOS: não foi possível remover {}: {error}",
                self.0.display()
            );
        }
    }
}

pub async fn serve(root: PathBuf, port: u16, open: bool) -> Result<()> {
    let root = root.canonicalize()?;
    wave_core::project::state_dir(&root)?;
    let _lock = wave_core::workspace::Lock::acquire(&root.join(".waveos/locks/web.lock"))?;
    let token = wave_core::security::random_token()?;
    let _token_file = PrivateFile::create(root.join(".waveos/web.token"), &token)?;
    let app = make_app(root, port, token.clone()).await?;
    Engine::new(
        app.root.clone(),
        Config::load(&app.root)?,
        app.store.clone(),
    )
    .recover()
    .await?;
    let listener = match tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).await
    {
        Ok(listener) => listener,
        Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => anyhow::bail!(
            "Port {port} is already in use; choose another one with wave ui --port PORT"
        ),
        Err(error) => return Err(error.into()),
    };
    let address = format!("http://127.0.0.1:{port}/?auth={token}");
    println!("WaveOS · {address}");
    let _launcher = if open {
        let launcher = PrivateFile::create(
            app.root.join(".waveos/web-open.html"),
            &format!(
                "<!doctype html><html><head><meta charset=\"utf-8\"><meta http-equiv=\"refresh\" content=\"0;url={address}\"></head><body><a href=\"{address}\">WaveOS</a></body></html>"
            ),
        )?;
        let program = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        if let Err(error) = std::process::Command::new(program).arg(&launcher.0).spawn() {
            eprintln!("WaveOS: não foi possível abrir o navegador ({error}); use o endereço acima");
        }
        Some(launcher)
    } else {
        None
    };
    let host = ProjectHost::new(app.clone());
    let scheduler = tokio::spawn(catalog::scheduler(host.clone()));
    let marketplace = tokio::spawn(keep_marketplace_fresh(host.clone()));
    let signal = crate::shutdown_signal()?;
    let stopped = Arc::new(Notify::new());
    let notify_stopped = stopped.clone();
    let shutdown_host = host.clone();
    let mut shutdown = host.shutdown.subscribe();
    drop(app);
    let watcher = tokio::spawn(async move {
        tokio::select! {
            _ = signal => {}
            _ = until_stopped(&mut shutdown) => {}
        }
        shutdown_host.stop_runs().await;
        notify_stopped.notify_one();
    });
    let result = axum::serve(listener, host.outer_router())
        .with_graceful_shutdown(async move { stopped.notified().await })
        .await;
    scheduler.abort();
    marketplace.abort();
    watcher.abort();
    let final_app = host.current();
    final_app.store.ensure_current_schema().await?;
    Engine::new(
        final_app.root.clone(),
        Config::load(&final_app.root)?,
        final_app.store.clone(),
    )
    .recover()
    .await?;
    wave_core::project::export_tasks(&final_app.root, &final_app.store).await?;
    result?;
    Ok(())
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]
pub(super) mod tests {
    use super::*;
    use futures::StreamExt;

    pub(crate) const SESSION: &str = "fixture-session-0123456789abcdefghijklmnop";

    #[tokio::test]
    async fn event_stream_finishes_when_shutdown_starts() {
        let root = tempfile::tempdir().unwrap();
        std::process::Command::new("git")
            .args(["init", "--quiet"])
            .current_dir(root.path())
            .output()
            .unwrap();
        wave_core::project::init(root.path()).await.unwrap();
        let app = make_app(root.path().to_owned(), 4321, SESSION.into())
            .await
            .unwrap();
        let response = events(State(app.clone())).await.into_response();
        let mut stream = response.into_body().into_data_stream();
        assert!(stream.next().await.is_some());
        app.begin_shutdown();
        assert!(
            tokio::time::timeout(Duration::from_millis(100), stream.next())
                .await
                .unwrap()
                .is_none()
        );
    }

    async fn fixture_app() -> (tempfile::TempDir, Shared) {
        let root = tempfile::tempdir().unwrap();
        std::process::Command::new("git")
            .args(["init", "--quiet"])
            .current_dir(root.path())
            .output()
            .unwrap();
        wave_core::project::init(root.path()).await.unwrap();
        let app = make_app(root.path().to_owned(), 4321, SESSION.into())
            .await
            .unwrap();
        (root, app)
    }

    async fn next_event(
        stream: &mut (
                 impl futures::Stream<Item = std::result::Result<axum::body::Bytes, axum::Error>> + Unpin
             ),
        wait: Duration,
    ) -> Option<String> {
        let mut text = String::new();
        loop {
            let frame = tokio::time::timeout(wait, stream.next()).await.ok()??;
            text.push_str(&String::from_utf8_lossy(&frame.unwrap()));
            if text.ends_with("\n\n") {
                return Some(text);
            }
        }
    }

    #[tokio::test]
    async fn event_stream_sends_snapshots_only_when_state_changes() {
        let (_root, app) = fixture_app().await;
        let response = events(State(app.clone())).await.into_response();
        let mut stream = response.into_body().into_data_stream();
        let first = next_event(&mut stream, Duration::from_secs(5))
            .await
            .unwrap();
        assert!(first.starts_with("event: snapshot"));
        assert!(
            next_event(&mut stream, Duration::from_millis(1500))
                .await
                .is_none()
        );
        app.store
            .record("TASK-NOISE", "agent_chunk", &"text")
            .await
            .unwrap();
        assert!(
            next_event(&mut stream, Duration::from_millis(600))
                .await
                .is_none()
        );
        app.store
            .insert(&wave_core::domain::Task::new(
                "TASK-SSE".into(),
                "fixture".into(),
                1,
                1,
            ))
            .await
            .unwrap();
        let changed = next_event(&mut stream, Duration::from_secs(2))
            .await
            .unwrap();
        assert!(changed.contains("TASK-SSE"));
        app.begin_shutdown();
    }

    async fn second_project() -> tempfile::TempDir {
        let second = tempfile::tempdir().unwrap();
        std::process::Command::new("git")
            .args(["init", "--quiet"])
            .current_dir(second.path())
            .output()
            .unwrap();
        wave_core::project::init(second.path()).await.unwrap();
        second
    }

    #[tokio::test]
    async fn scheduler_runs_the_schedules_of_the_active_project() {
        let (_first, app) = fixture_app().await;
        let host = ProjectHost::new(app);
        let scheduler = tokio::spawn(catalog::scheduler(host.clone()));
        let second = second_project().await;
        host.switch_to(second.path().canonicalize().unwrap())
            .await
            .unwrap();
        let active = host.current();
        active
            .store
            .put_document(
                "schedules",
                "NIGHTLY",
                &json!({"id":"NIGHTLY","title":"Nightly","task_id":"MISSING","interval_secs":60,"enabled":true,"max_runs":1,"remaining_micros":100,"runs":0,"next_run":0,"last_error":null}),
            )
            .await
            .unwrap();
        let mut fired = false;
        for _ in 0..50 {
            let schedule = active
                .store
                .document("schedules", "NIGHTLY")
                .await
                .unwrap()
                .unwrap();
            if !schedule["last_error"].is_null() {
                fired = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        scheduler.abort();
        active.begin_shutdown();
        assert!(fired);
    }

    #[tokio::test]
    async fn shutdown_stops_runs_left_in_a_previous_project() {
        let (_first, app) = fixture_app().await;
        let host = ProjectHost::new(app.clone());
        let second = second_project().await;
        host.switch_to(second.path().canonicalize().unwrap())
            .await
            .unwrap();
        let marker = Arc::new(());
        let (held, alive) = (app.clone(), marker.clone());
        let job = tokio::spawn(async move {
            let _held = (held, alive);
            std::future::pending::<()>().await;
        });
        app.runs.lock().await.insert("LATE".into(), job);
        drop(app);
        tokio::time::timeout(Duration::from_secs(5), host.stop_runs())
            .await
            .unwrap();
        assert_eq!(Arc::strong_count(&marker), 1);
    }

    #[tokio::test]
    async fn event_stream_reports_changes_written_by_another_process() {
        let (root, app) = fixture_app().await;
        let response = events(State(app.clone())).await.into_response();
        let mut stream = response.into_body().into_data_stream();
        next_event(&mut stream, Duration::from_secs(5))
            .await
            .unwrap();
        let other = Store::open(root.path()).await.unwrap();
        other
            .insert(&wave_core::domain::Task::new(
                "TASK-EXTERNAL".into(),
                "fixture".into(),
                1,
                1,
            ))
            .await
            .unwrap();
        let changed = next_event(&mut stream, EXTERNAL_CHANGE_POLL * 3)
            .await
            .unwrap();
        assert!(changed.contains("TASK-EXTERNAL"));
        app.begin_shutdown();
    }
}
