pub mod web;

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream},
    sync::{Notify, OwnedSemaphorePermit, Semaphore, mpsc},
    task::JoinSet,
};
use wave_core::{
    automations::{AutomationService, Target},
    checkins::CheckinService,
    config::Config,
    contracts::SnapshotService,
    delegation::cancel_task,
    domain::State,
    engine::Engine,
    events::{EventScope, EventStore},
    ipc,
    loops::LoopService,
    project,
    redaction::Redactor,
    store::{Store, validate_id},
    workspace::Lock,
};

struct SocketGuard(PathBuf);
impl Drop for SocketGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Request {
    Ping,
    Status,
    Overview,
    DomainEvents {
        #[serde(default)]
        after: Option<u64>,
        #[serde(default)]
        limit: Option<u32>,
    },
    Events {
        id: String,
    },
    Run {
        id: String,
    },
    Recover,
    Cancel {
        id: String,
    },
    Approve {
        id: String,
        #[serde(default)]
        permission: Option<String>,
        #[serde(default)]
        extra_micros: u64,
        #[serde(default)]
        extra_tokens: u64,
    },
    Shutdown,
}

enum Outcome {
    Reply(Value),
    Run(Admitted),
    Shutdown,
}

enum Fired {
    Task(Admitted),
    Loop(String, OwnedSemaphorePermit),
    Checkin(String, String, OwnedSemaphorePermit),
}

struct Admitted {
    id: String,
    _permit: OwnedSemaphorePermit,
}

#[derive(Clone)]
struct Daemon {
    root: PathBuf,
    config: Config,
    store: Store,
    engine: Engine,
    runs: Arc<Semaphore>,
}

impl Daemon {
    async fn open(root: PathBuf, config: Config) -> Result<Self> {
        config.validate()?;
        let root = root.canonicalize()?;
        let store = Store::open(&root).await?;
        let engine = Engine::new(root.clone(), config.clone(), store.clone());
        Ok(Self {
            root,
            config,
            store,
            engine,
            runs: Arc::new(Semaphore::new(8)),
        })
    }

    fn parse(line: &str) -> Result<Request> {
        if line.len() > 65_536 {
            bail!("Request too large");
        }
        serde_json::from_str(line).context("Invalid request")
    }

    async fn dispatch(&self, request: Request) -> Result<Outcome> {
        let reply = match request {
            Request::Ping => json!({"ok":true,"version":env!("CARGO_PKG_VERSION")}),
            Request::Status => json!({"ok":true,"tasks":self.store.list().await?}),
            Request::Overview => {
                let scope = EventScope::profile(&self.store.active_profile_id().await?);
                let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
                let snapshot = SnapshotService::new(self.store.clone())
                    .read(&scope, i64::try_from(now)?)
                    .await?;
                self.redacted(json!({"ok":true,"overview":snapshot}))
                    .await?
            }
            Request::DomainEvents { after, limit } => {
                let scope = EventScope::profile(&self.store.active_profile_id().await?);
                let page = EventStore::new(self.store.clone())
                    .read(&scope, after, limit.unwrap_or(100))
                    .await?;
                self.redacted(json!({"ok":true,"page":page})).await?
            }
            Request::Events { id } => {
                validate_id(&id)?;
                json!({"ok":true,"events":self.store.events(&id).await?})
            }
            Request::Run { id } => return Ok(Outcome::Run(self.admit(id).await?)),
            Request::Recover => json!({"ok":true,"recovered":self.engine.recover().await?}),
            Request::Cancel { id } => {
                cancel(&self.root, &self.store, &id).await?;
                json!({"ok":true})
            }
            Request::Approve {
                id,
                permission,
                extra_micros,
                extra_tokens,
            } => {
                self.engine
                    .approve(&id, permission, extra_micros, extra_tokens)
                    .await?;
                json!({"ok":true})
            }
            Request::Shutdown => return Ok(Outcome::Shutdown),
        };
        Ok(Outcome::Reply(reply))
    }

    async fn redacted(&self, mut value: Value) -> Result<Value> {
        Redactor::for_config(&self.config, &self.store)
            .await?
            .redact_json(&mut value);
        Ok(value)
    }

    async fn admit(&self, id: String) -> Result<Admitted> {
        validate_id(&id)?;
        let permit = self
            .runs
            .clone()
            .try_acquire_owned()
            .map_err(|_| anyhow::anyhow!("Execution capacity reached; retry later"))?;
        let task = self.store.get(&id).await?;
        anyhow::ensure!(task.state == State::Planned, "Task is {:?}", task.state);
        Ok(Admitted {
            id,
            _permit: permit,
        })
    }

    async fn execute(&self, admitted: &Admitted) -> Result<()> {
        let result = self
            .engine
            .run(&admitted.id)
            .await
            .map_err(anyhow::Error::from);
        if let Err(error) = &result {
            let message = self.redact(error).await;
            self.store
                .record(&admitted.id, "execution_error", &message)
                .await?;
        }
        project::export_tasks(&self.root, &self.store).await?;
        result
    }

    async fn schedule(&self, fired: &mpsc::UnboundedSender<Fired>) -> Result<()> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs())?;
        AutomationService::new(self.root.clone(), self.store.clone())
            .run_once(now, |target| async move {
                let admitted = match target {
                    Target::Task(id) => self.admit(id).await.map(Fired::Task),
                    Target::Loop(id) => self
                        .runs
                        .clone()
                        .try_acquire_owned()
                        .map(|permit| Fired::Loop(id, permit))
                        .map_err(anyhow::Error::from),
                };
                match admitted {
                    Ok(job) => fired.send(job).map_err(|error| error.to_string()),
                    Err(error) => Err(self.redact(&error).await),
                }
            })
            .await?;
        let checkins =
            CheckinService::new(self.root.clone(), self.config.clone(), self.store.clone());
        for (instance, firing) in checkins.claim_due(now).await? {
            if let Ok(permit) = self.runs.clone().try_acquire_owned() {
                fired.send(Fired::Checkin(instance, firing, permit))?;
            }
        }
        Ok(())
    }

    async fn run_fired(&self, fired: Fired) {
        let (id, result) = match fired {
            Fired::Task(admitted) => (admitted.id.clone(), self.execute(&admitted).await),
            Fired::Loop(id, _permit) => {
                let loops =
                    LoopService::new(self.root.clone(), self.config.clone(), self.store.clone());
                let result = loops.drive(&id).await.map(|_| ()).map_err(Into::into);
                (id, result)
            }
            Fired::Checkin(instance, firing, _permit) => {
                let checkins =
                    CheckinService::new(self.root.clone(), self.config.clone(), self.store.clone());
                let result = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_err(anyhow::Error::from);
                let result = match result {
                    Ok(now) => checkins
                        .evaluate(&instance, &firing, now.as_secs())
                        .await
                        .map(|_| ())
                        .map_err(Into::into),
                    Err(error) => Err(error),
                };
                (instance, result)
            }
        };
        if let Err(error) = result {
            eprintln!(
                "wave-daemon: automation target {id} failed: {}",
                self.redact(&error).await
            );
        }
    }

    async fn redact(&self, error: &anyhow::Error) -> String {
        match Redactor::for_config(&self.config, &self.store).await {
            Ok(redactor) => redactor.redact(&format!("{error:#}")),
            Err(_) => "Unable to load the credential redaction policy".into(),
        }
    }

    async fn failure(&self, error: &anyhow::Error) -> Value {
        json!({"error":self.redact(error).await})
    }
}

pub fn shutdown_signal() -> Result<impl std::future::Future<Output = ()>> {
    use tokio::signal::unix::{SignalKind, signal};
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;
    let mut hangup = signal(SignalKind::hangup())?;
    Ok(async move {
        tokio::select! {
            _ = interrupt.recv() => {}
            _ = terminate.recv() => {}
            _ = hangup.recv() => {}
        }
    })
}

fn accepted(
    result: std::io::Result<(UnixStream, tokio::net::unix::SocketAddr)>,
) -> Option<UnixStream> {
    match result {
        Ok((stream, _)) => Some(stream),
        Err(error) => {
            eprintln!("wave-daemon: accept failed: {error}");
            None
        }
    }
}

pub async fn serve(root: PathBuf, config: Config) -> Result<()> {
    let signal = shutdown_signal()?;
    tokio::pin!(signal);
    let daemon = Daemon::open(root, config).await?;
    let root = daemon.root.clone();
    let _lock = Lock::acquire(&root.join(".waveos/locks/daemon.lock"))?;
    let socket = ipc::socket_path(&root)?;
    if socket.exists() {
        std::fs::remove_file(&socket)?;
    }
    let listener = UnixListener::bind(&socket)
        .with_context(|| format!("Cannot bind private Unix socket {}", socket.display()))?;
    let _socket_guard = SocketGuard(socket.clone());
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600))?;
    }
    daemon.engine.recover().await?;
    let stop = Arc::new(Notify::new());
    let permits = Arc::new(Semaphore::new(32));
    let mut clients = JoinSet::new();
    let (fired, mut jobs) = mpsc::unbounded_channel();
    let mut ticker = tokio::time::interval(Duration::from_secs(1));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut fenced = Ok(());
    loop {
        tokio::select! {
            _ = ticker.tick() => {
                if let Err(error) = daemon.store.ensure_current_schema().await {
                    fenced = Err(error);
                    break;
                }
                if let Err(error) = daemon.schedule(&fired).await {
                    eprintln!("wave-daemon: scheduler failed: {}", daemon.redact(&error).await);
                }
            }
            Some(job) = jobs.recv() => {
                let daemon = daemon.clone();
                clients.spawn(async move { daemon.run_fired(job).await });
            }
            result = listener.accept() => {
                let Some(stream) = accepted(result) else {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                };
                let Ok(permit) = permits.clone().try_acquire_owned() else {
                    eprintln!("wave-daemon: connection limit reached; closing new connection");
                    continue;
                };
                let daemon = daemon.clone();
                let stop = stop.clone();
                clients.spawn(async move {
                    let _permit = permit;
                    if let Err(error) = connection(stream, &daemon, &stop).await {
                        eprintln!("wave-daemon: connection failed: {}", daemon.redact(&error).await);
                    }
                });
            }
            _ = stop.notified() => break,
            _ = &mut signal => break,
            Some(_) = clients.join_next(), if !clients.is_empty() => {},
        }
    }
    clients.abort_all();
    while clients.join_next().await.is_some() {}
    fenced?;
    daemon.engine.recover().await?;
    project::export_tasks(&root, &daemon.store).await?;
    daemon.store.close().await;
    Ok(())
}

pub async fn serve_stdio(root: PathBuf, config: Config) -> Result<()> {
    let daemon = Daemon::open(root, config).await?;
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
        let outcome = match Daemon::parse(&line) {
            Ok(request) => daemon.dispatch(request).await,
            Err(error) => Err(error),
        };
        let (response, shutdown) = match outcome {
            Ok(Outcome::Reply(value)) => (value, false),
            Ok(Outcome::Shutdown) => (json!({"ok":true}), true),
            Ok(Outcome::Run(admitted)) => match daemon.execute(&admitted).await {
                Ok(()) => (
                    json!({"ok":true,"task":daemon.store.get(&admitted.id).await?}),
                    false,
                ),
                Err(error) => (daemon.failure(&error).await, false),
            },
            Err(error) => (daemon.failure(&error).await, false),
        };
        write_response(&mut output, response).await?;
        if shutdown {
            break;
        }
    }
    project::export_tasks(&daemon.root, &daemon.store).await?;
    daemon.store.close().await;
    Ok(())
}

async fn connection(mut stream: UnixStream, daemon: &Daemon, stop: &Notify) -> Result<()> {
    let (read, mut write) = stream.split();
    let mut reader = BufReader::new(read.take(65_537));
    let mut line = String::new();
    tokio::time::timeout(Duration::from_secs(5), reader.read_line(&mut line)).await??;
    let outcome = match Daemon::parse(&line) {
        Ok(request) => daemon.dispatch(request).await,
        Err(error) => Err(error),
    };
    match outcome {
        Ok(Outcome::Reply(value)) => write_response(&mut write, value).await,
        Ok(Outcome::Shutdown) => {
            write_response(&mut write, json!({"ok":true})).await?;
            stop.notify_one();
            Ok(())
        }
        Ok(Outcome::Run(admitted)) => {
            write_response(&mut write, json!({"ok":true,"accepted":admitted.id})).await?;
            match daemon.execute(&admitted).await {
                Ok(()) => Ok(()),
                Err(error) => {
                    eprintln!(
                        "wave-daemon: task {} failed: {}",
                        admitted.id,
                        daemon.redact(&error).await
                    );
                    Ok(())
                }
            }
        }
        Err(error) => write_response(&mut write, daemon.failure(&error).await).await,
    }
}

async fn write_response(writer: &mut (impl AsyncWriteExt + Unpin), response: Value) -> Result<()> {
    let mut bytes = serde_json::to_vec(&response)?;
    bytes.push(b'\n');
    writer.write_all(&bytes).await?;
    writer.flush().await?;
    Ok(())
}

pub async fn cancel(root: &Path, store: &Store, id: &str) -> Result<()> {
    Ok(cancel_task(root, store, id).await?)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_failed_accept_is_skipped_instead_of_stopping_the_daemon() {
        assert!(super::accepted(Err(std::io::Error::other("too many open files"))).is_none());
    }
}
