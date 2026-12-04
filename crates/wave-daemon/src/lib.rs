pub mod web;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream},
    sync::{Notify, Semaphore},
    task::JoinSet,
};
use wave_core::{
    config::Config,
    domain::State,
    engine::Engine,
    project, provider,
    store::{Store, validate_id},
    workspace::Lock,
};

struct SocketGuard(PathBuf);
impl Drop for SocketGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub async fn serve(root: PathBuf, config: Config) -> Result<()> {
    config.validate()?;
    let root = root.canonicalize()?;
    let _lock = Lock::acquire(&root.join(".waveos/locks/daemon.lock"))?;
    let socket = root.join(".waveos/daemon.sock");
    if socket.exists() {
        std::fs::remove_file(&socket)?;
    }
    let listener = UnixListener::bind(&socket).context("Cannot bind private Unix socket")?;
    let _socket_guard = SocketGuard(socket.clone());
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600))?;
    }
    let store = Store::open(&root).await?;
    let engine = Engine::new(root.clone(), config, store.clone());
    engine.recover().await?;
    let stop = Arc::new(Notify::new());
    let permits = Arc::new(Semaphore::new(32));
    let runs = Arc::new(Semaphore::new(8));
    let mut clients = JoinSet::new();
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let (stream, _) = accepted?;
                let permit = match permits.clone().try_acquire_owned() { Ok(permit) => permit, Err(_) => continue };
                let root = root.clone(); let engine = engine.clone(); let store = store.clone(); let stop = stop.clone(); let runs = runs.clone();
                clients.spawn(async move {
                    let _permit = permit;
                    let _ = connection(stream, &root, &engine, &store, stop, runs).await;
                });
            }
            _ = stop.notified() => break,
            _ = tokio::signal::ctrl_c() => break,
            _ = terminate.recv() => break,
            Some(_) = clients.join_next(), if !clients.is_empty() => {},
        }
    }
    clients.abort_all();
    while clients.join_next().await.is_some() {}
    engine.recover().await?;
    project::export_tasks(&root, &store).await?;
    store.close().await;
    Ok(())
}

pub async fn serve_stdio(root: PathBuf, config: Config) -> Result<()> {
    config.validate()?;
    let root = root.canonicalize()?;
    let store = Store::open(&root).await?;
    let engine = Engine::new(root.clone(), config, store.clone());
    let mut reader = BufReader::new(tokio::io::stdin());
    let mut output = tokio::io::stdout();
    loop {
        let mut line = String::new();
        let mut limited = (&mut reader).take(65_537);
        let count = limited.read_line(&mut line).await?;
        if count == 0 {
            break;
        }
        if line.len() > 65_536 {
            bail!("Request too large");
        }
        let request: Value = match serde_json::from_str(&line) {
            Ok(request) => request,
            Err(_) => {
                write_response(&mut output, json!({"error":"Invalid JSON request"})).await?;
                continue;
            }
        };
        let method = request
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let result: Result<Value> = async {
            let id = || {
                request
                    .get("id")
                    .and_then(Value::as_str)
                    .context("Task ID required")
            };
            match method {
                "ping" => Ok(json!({"ok":true,"version":env!("CARGO_PKG_VERSION")})),
                "status" => Ok(json!({"ok":true,"tasks":store.list().await?})),
                "events" => Ok(json!({"ok":true,"events":store.events(id()?).await?})),
                "run" => {
                    let id = id()?;
                    engine.run(id).await?;
                    Ok(json!({"ok":true,"task":store.get(id).await?}))
                }
                "recover" => Ok(json!({"ok":true,"recovered":engine.recover().await?})),
                "cancel" => {
                    cancel(&root, &store, id()?).await?;
                    Ok(json!({"ok":true}))
                }
                "approve" => {
                    engine
                        .approve(
                            id()?,
                            request
                                .get("permission")
                                .and_then(Value::as_str)
                                .map(str::to_owned),
                            request
                                .get("extra_micros")
                                .and_then(Value::as_u64)
                                .unwrap_or(0),
                            request
                                .get("extra_tokens")
                                .and_then(Value::as_u64)
                                .unwrap_or(0),
                        )
                        .await?;
                    Ok(json!({"ok":true}))
                }
                "shutdown" => Ok(json!({"ok":true})),
                _ => bail!("Unknown method"),
            }
        }
        .await;
        let response = match result {
            Ok(value) => value,
            Err(error) => json!({"error":provider::redact(&error.to_string(),"WAVE_API_KEY")}),
        };
        write_response(&mut output, response).await?;
        if method == "shutdown" {
            break;
        }
    }
    project::export_tasks(&root, &store).await?;
    store.close().await;
    Ok(())
}

async fn connection(
    mut stream: UnixStream,
    root: &Path,
    engine: &Engine,
    store: &Store,
    stop: Arc<Notify>,
    runs: Arc<Semaphore>,
) -> Result<()> {
    let (read, mut write) = stream.split();
    let mut reader = BufReader::new(read.take(65_537));
    let mut line = String::new();
    tokio::time::timeout(Duration::from_secs(5), reader.read_line(&mut line)).await??;
    if line.len() > 65_536 {
        bail!("Request too large");
    }
    let request: Value = serde_json::from_str(&line)?;
    let method = request
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if method == "run" {
        let _run_permit = match runs.try_acquire_owned() {
            Ok(permit) => permit,
            Err(_) => {
                write_response(
                    &mut write,
                    json!({"error":"Execution capacity reached; retry later"}),
                )
                .await?;
                return Ok(());
            }
        };
        let id = request
            .get("id")
            .and_then(Value::as_str)
            .context("Task ID required")?;
        validate_id(id)?;
        let task = store.get(id).await?;
        if task.state != State::Planned {
            write_response(
                &mut write,
                json!({"error":format!("Task is {:?}",task.state)}),
            )
            .await?;
            return Ok(());
        }
        write_response(&mut write, json!({"ok":true,"accepted":id})).await?;
        if let Err(error) = engine.run(id).await {
            store
                .record(
                    id,
                    "execution_error",
                    &provider::redact(&error.to_string(), "WAVE_API_KEY"),
                )
                .await?;
        }
        project::export_tasks(root, store).await?;
        return Ok(());
    }
    let result: Result<Value> = async {
        match method {
            "ping" => Ok(json!({"ok":true,"version":env!("CARGO_PKG_VERSION")})),
            "status" => Ok(json!({"ok":true,"tasks":store.list().await?})),
            "events" => Ok(json!({"ok":true,"events":store.events(request.get("id").and_then(Value::as_str).context("Task ID required")?).await?})),
            "cancel" => { cancel(root, store, request.get("id").and_then(Value::as_str).context("Task ID required")?).await?; Ok(json!({"ok":true})) },
            "approve" => {
                engine.approve(request.get("id").and_then(Value::as_str).context("Task ID required")?, request.get("permission").and_then(Value::as_str).map(str::to_owned), request.get("extra_micros").and_then(Value::as_u64).unwrap_or(0), request.get("extra_tokens").and_then(Value::as_u64).unwrap_or(0)).await?;
                Ok(json!({"ok":true}))
            }
            "shutdown" => Ok(json!({"ok":true})),
            _ => bail!("Unknown method"),
        }
    }.await;
    let response = match result {
        Ok(value) => value,
        Err(error) => json!({"error":provider::redact(&error.to_string(),"WAVE_API_KEY")}),
    };
    write_response(&mut write, response).await?;
    if method == "shutdown" {
        stop.notify_one();
    }
    Ok(())
}

async fn write_response(writer: &mut (impl AsyncWriteExt + Unpin), response: Value) -> Result<()> {
    let mut bytes = serde_json::to_vec(&response)?;
    bytes.push(b'\n');
    writer.write_all(&bytes).await?;
    writer.flush().await?;
    Ok(())
}

pub async fn cancel(root: &Path, store: &Store, id: &str) -> Result<()> {
    validate_id(id)?;
    let task = store.get(id).await?;
    if task.state.active() {
        std::fs::create_dir_all(root.join(".waveos/cancel"))?;
        std::fs::write(root.join(".waveos/cancel").join(id), b"cancel")?;
    } else if matches!(task.state, State::Planned | State::NeedsYou) {
        let _lock = Lock::acquire(&root.join(format!(".waveos/locks/task-{id}.lock")))?;
        store
            .transition(id, State::Canceled, Some("Canceled by user".into()))
            .await?;
    } else {
        bail!("Task is already terminal");
    }
    Ok(())
}
