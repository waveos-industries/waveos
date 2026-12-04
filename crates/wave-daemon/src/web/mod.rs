mod catalog;
mod extensions;
mod files;
mod marketplace;
mod profiles;
mod tasks;
mod terminal;

use anyhow::Result;
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Request, State},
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
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};
use tokio::sync::{Mutex, Notify, Semaphore};
use wave_core::redaction::Redactor;
use wave_core::{config::Config, engine::Engine, store::Store};

pub(super) struct App {
    root: PathBuf,
    store: Store,
    secrets: wave_core::extensions::secrets::SecretStore,
    oauth_logins: Mutex<HashMap<String, wave_core::extensions::oauth::PendingLogin>>,
    port: u16,
    runs: Mutex<HashMap<String, tokio::task::JoinHandle<()>>>,
    capacity: Arc<Semaphore>,
    terminal_active: AtomicBool,
    stopping: AtomicBool,
    terminal_cancel: Notify,
}

impl App {
    async fn redactor(&self) -> Result<Redactor> {
        Ok(Redactor::for_config(&Config::load(&self.root)?, &self.store).await?)
    }
}

type Shared = Arc<App>;
pub(super) struct ApiError(String);
pub(super) type ApiResult<T> = std::result::Result<T, ApiError>;
impl<E: Into<anyhow::Error>> From<E> for ApiError {
    fn from(error: E) -> Self {
        Self(format!("{:#}", error.into()))
    }
}
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (StatusCode::BAD_REQUEST, Json(json!({"error":self.0}))).into_response()
    }
}

async fn make_app(root: PathBuf, port: u16) -> Result<Shared> {
    let root = root.canonicalize()?;
    Config::load(&root)?;
    let secrets = wave_core::extensions::secrets::SecretStore::system(&root);
    let app = Arc::new(App {
        store: Store::open(&root).await?,
        secrets,
        oauth_logins: Mutex::new(HashMap::new()),
        root,
        port,
        runs: Mutex::new(HashMap::new()),
        capacity: Arc::new(Semaphore::new(8)),
        terminal_active: AtomicBool::new(false),
        stopping: AtomicBool::new(false),
        terminal_cancel: Notify::new(),
    });
    Ok(app)
}

pub async fn application(root: PathBuf, port: u16) -> Result<Router> {
    Ok(routes(make_app(root, port).await?))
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
        .route("/api/snapshot", get(snapshot))
        .route("/api/events", get(events))
        .route("/api/tasks", post(tasks::create))
        .route(
            "/api/tasks/{id}",
            get(tasks::detail).put(tasks::update).delete(tasks::remove),
        )
        .route("/api/tasks/{id}/run", post(tasks::run))
        .route("/api/tasks/{id}/restore", post(tasks::restore))
        .route("/api/tasks/{id}/approve", post(tasks::approve))
        .route("/api/tasks/{id}/cancel", post(tasks::cancel))
        .route("/api/config", put(catalog::config))
        .route(
            "/api/agents/{id}",
            put(catalog::agent).delete(catalog::delete_agent),
        )
        .route("/api/plans", post(catalog::plan))
        .route("/api/recover", post(tasks::recover))
        .route("/api/profiles", get(profiles::list).post(profiles::create))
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
        .route("/api/marketplace", get(marketplace::browse))
        .route("/api/marketplace/sections", get(marketplace::sections))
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
        .route("/api/terminal", post(terminal::execute))
        .route("/api/terminal/cancel", post(terminal::cancel))
        .route("/api/schedules/{id}/toggle", post(catalog::toggle_schedule))
        .route(
            "/api/schedules/{id}",
            put(catalog::schedule).delete(catalog::delete_schedule),
        )
        .layer(DefaultBodyLimit::max(2_000_000))
        .layer(middleware::from_fn_with_state(app.clone(), guard))
        .with_state(app)
}

async fn guard(State(app): State<Shared>, request: Request, next: Next) -> Response {
    if app.stopping.load(std::sync::atomic::Ordering::Acquire) {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error":"WaveOS está encerrando"})),
        )
            .into_response();
    }
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let allowed =
        host == format!("127.0.0.1:{}", app.port) || host == format!("localhost:{}", app.port);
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
    if !allowed || (mutation && (!safe_origin || !marked)) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({"error":"Acesso local de mesma origem necessário"})),
        )
            .into_response();
    }
    let redactor = if request.uri().path().starts_with("/api/") {
        match app.redactor().await {
            Ok(redactor) => Some(redactor),
            Err(_) => return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error":"Não foi possível carregar a política de proteção de credenciais"}))).into_response(),
        }
    } else {
        None
    };
    let mut response = next.run(request).await;
    if (response.status().is_client_error() || response.status().is_server_error())
        && let Some(redactor) = redactor
    {
        let (mut parts, body) = response.into_parts();
        let body = match axum::body::to_bytes(body, 2_000_000).await {
            Ok(bytes) => match serde_json::from_slice::<Value>(&bytes) {
                Ok(mut value) => {
                    redactor.redact_json(&mut value);
                    value.to_string()
                }
                Err(_) => redactor.redact(&String::from_utf8_lossy(&bytes)),
            },
            Err(_) => json!({"error":"Não foi possível ler a resposta de erro"}).to_string(),
        };
        parts.headers.remove(header::CONTENT_LENGTH);
        response = Response::from_parts(parts, axum::body::Body::from(body));
    }
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        header::HeaderValue::from_static("nosniff"),
    );
    response.headers_mut().insert(header::CONTENT_SECURITY_POLICY,header::HeaderValue::from_static("default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'"));
    response
}

async fn snapshot(State(app): State<Shared>) -> ApiResult<Json<Value>> {
    Ok(Json(snapshot_value(&app).await?))
}
async fn snapshot_value(app: &Shared) -> Result<Value> {
    let config = Config::load(&app.root)?;
    let agents = app.store.documents("agents").await?;
    let history = app.store.documents("terminal").await?;
    let schedules = app.store.documents("schedules").await?;
    let profiles = app.store.profiles().await?;
    let active_profile = app.store.active_profile().await?;
    let extensions =
        wave_core::extensions::lifecycle::list_views(&app.store, &active_profile.id).await?;
    let marketplace_sources = app.store.marketplace_sources().await?;
    let redactor = Redactor::for_config(&config, &app.store).await?;
    let mut value = json!({"version":env!("CARGO_PKG_VERSION"),"project":{"name":app.root.file_name().and_then(|s|s.to_str()).unwrap_or("Projeto"),"path":app.root},"tasks":app.store.list().await?,"config":config,"agents":agents,"terminal":{"active":app.terminal_active.load(std::sync::atomic::Ordering::Acquire),"history":history},"schedules":schedules,"profiles":profiles,"active_profile":active_profile.id,"extensions":extensions,"marketplace_sources":marketplace_sources});
    redactor.redact_json(&mut value);
    Ok(value)
}

async fn events(
    State(app): State<Shared>,
) -> Sse<impl futures::Stream<Item = std::result::Result<Event, std::convert::Infallible>>> {
    let stream = futures::stream::unfold((app, true), |(app, first)| async move {
        if app.stopping.load(std::sync::atomic::Ordering::Acquire) {
            return None;
        }
        if !first {
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        if app.stopping.load(std::sync::atomic::Ordering::Acquire) {
            return None;
        }
        let event = match snapshot_value(&app).await {
            Ok(value) => Event::default().event("snapshot").data(value.to_string()),
            Err(error) => {
                let message = match app.redactor().await {
                    Ok(redactor) => redactor.redact(&error.to_string()),
                    Err(_) => {
                        "Não foi possível carregar o estado e a política de proteção de credenciais"
                            .into()
                    }
                };
                Event::default().event("problem").data(message)
            }
        };
        Some((Ok(event), (app, false)))
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}

pub(super) async fn wait_shutdown(app: &Shared) {
    while !app.stopping.load(std::sync::atomic::Ordering::Acquire) {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

pub async fn serve(root: PathBuf, port: u16, open: bool) -> Result<()> {
    let root = root.canonicalize()?;
    let _lock = wave_core::workspace::Lock::acquire(&root.join(".waveos/locks/web.lock"))?;
    let app = make_app(root, port).await?;
    Engine::new(
        app.root.clone(),
        Config::load(&app.root)?,
        app.store.clone(),
    )
    .recover()
    .await?;
    let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).await?;
    println!("WaveOS · http://127.0.0.1:{port}");
    if open {
        let program = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        let _ = std::process::Command::new(program)
            .arg(format!("http://127.0.0.1:{port}"))
            .spawn();
    }
    let scheduler = tokio::spawn(catalog::scheduler(app.clone()));
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let stopped = Arc::new(Notify::new());
    let signal = stopped.clone();
    let shutdown_app = app.clone();
    let watcher = tokio::spawn(async move {
        tokio::select! {_=tokio::signal::ctrl_c()=>{},_=terminate.recv()=>{}}
        shutdown_app
            .stopping
            .store(true, std::sync::atomic::Ordering::Release);
        shutdown_app.terminal_cancel.notify_one();
        for (_, job) in shutdown_app.runs.lock().await.drain() {
            job.abort();
            let _ = job.await;
        }
        signal.notify_one();
    });
    let result = axum::serve(listener, routes(app.clone()))
        .with_graceful_shutdown(async move { stopped.notified().await })
        .await;
    scheduler.abort();
    watcher.abort();
    Engine::new(
        app.root.clone(),
        Config::load(&app.root)?,
        app.store.clone(),
    )
    .recover()
    .await?;
    wave_core::project::export_tasks(&app.root, &app.store).await?;
    result?;
    Ok(())
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]
mod tests {
    use super::*;
    use futures::StreamExt;

    #[tokio::test]
    async fn event_stream_finishes_when_shutdown_starts() {
        let root = tempfile::tempdir().unwrap();
        std::process::Command::new("git")
            .args(["init", "--quiet"])
            .current_dir(root.path())
            .output()
            .unwrap();
        wave_core::project::init(root.path()).await.unwrap();
        let app = make_app(root.path().to_owned(), 4321).await.unwrap();
        let response = events(State(app.clone())).await.into_response();
        let mut stream = response.into_body().into_data_stream();
        assert!(stream.next().await.is_some());
        app.stopping
            .store(true, std::sync::atomic::Ordering::Release);
        assert!(
            tokio::time::timeout(Duration::from_millis(100), stream.next())
                .await
                .unwrap()
                .is_none()
        );
    }
}
