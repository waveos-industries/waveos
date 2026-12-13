use super::*;
use axum::{
    extract::{
        Query,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::HeaderMap,
};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde::Deserialize;
use std::{
    io::{Read, Write},
    path::Path,
    sync::atomic::Ordering,
};
use tokio::sync::mpsc;
use wave_core::workspace::Lock;

const SHELL_STARTUP_LIMIT: Duration = Duration::from_secs(5);

#[derive(Deserialize)]
pub(super) struct Open {
    task: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Resize {
    cols: u16,
    rows: u16,
}

pub(super) async fn open(
    State(app): State<Shared>,
    Query(input): Query<Open>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> ApiResult<Response> {
    let text = |name| headers.get(name).and_then(|value| value.to_str().ok());
    let host = text(header::HOST).unwrap_or_default();
    if text(header::ORIGIN) != Some(format!("http://{host}").as_str()) {
        return Ok(forbidden());
    }
    let root = files::workspace(&app, input.task.as_deref()).await?;
    if let Err(error) = permit(&app, input.task.as_deref()).await {
        return Err(super::conflict(&error.to_string()).into());
    }
    let shell = Shell::spawn(&root)?;
    Ok(upgrade.on_upgrade(move |socket| relay(socket, app, input.task, shell)))
}

async fn permit(app: &Shared, task: Option<&str>) -> anyhow::Result<Lock> {
    let lock = files::writer_lock(app, task).await?;
    anyhow::ensure!(
        !app.store.any_active().await?,
        "Aguarde ou pare os agentes antes de executar comandos manuais"
    );
    Ok(lock)
}

struct Running {
    app: Shared,
    _lock: Lock,
}

impl Running {
    fn new(app: Shared, lock: Lock) -> Self {
        app.pty_running.fetch_add(1, Ordering::AcqRel);
        Self { app, _lock: lock }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.app.pty_running.fetch_sub(1, Ordering::AcqRel);
    }
}

struct Shell {
    master: Box<dyn MasterPty + Send>,
    child: Box<dyn Child + Send + Sync>,
    input: std::sync::mpsc::Sender<Vec<u8>>,
    output: mpsc::Receiver<Vec<u8>>,
}

fn size(cols: u16, rows: u16) -> PtySize {
    PtySize {
        rows: rows.max(1),
        cols: cols.max(1),
        pixel_width: 0,
        pixel_height: 0,
    }
}

impl Shell {
    fn spawn(root: &Path) -> anyhow::Result<Self> {
        let pair = native_pty_system().openpty(size(80, 24))?;
        let program = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
        let mut command = CommandBuilder::new(program);
        command.cwd(root);
        command.env("TERM", "xterm-256color");
        command.env("TERM_PROGRAM", "WaveOS");
        command.env_remove("TERM_PROGRAM_VERSION");
        command.env_remove("TERM_SESSION_ID");
        let child = pair.slave.spawn_command(command)?;
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader()?;
        let mut writer = pair.master.take_writer()?;
        let (input, typed) = std::sync::mpsc::channel::<Vec<u8>>();
        let (printed, output) = mpsc::channel(64);
        std::thread::spawn(move || {
            let mut buffer = [0_u8; 8192];
            while let Ok(count) = reader.read(&mut buffer) {
                if count == 0 || printed.blocking_send(buffer[..count].to_vec()).is_err() {
                    break;
                }
            }
        });
        std::thread::spawn(move || {
            for bytes in typed {
                if writer.write_all(&bytes).is_err() || writer.flush().is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            master: pair.master,
            child,
            input,
            output,
        })
    }

    fn foreground_job(&self) -> Option<i32> {
        let leader = self.master.process_group_leader()?;
        (Some(leader.unsigned_abs()) != self.child.process_id()).then_some(leader)
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        if let Some(group) = self.foreground_job() {
            let _ = std::process::Command::new("/bin/kill")
                .args(["-KILL", "--", &format!("-{group}")])
                .stderr(std::process::Stdio::null())
                .status();
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

async fn relay(mut socket: WebSocket, app: Shared, task: Option<String>, mut shell: Shell) {
    let mut running: Option<Running> = None;
    let mut stop = app.monitor_stop.subscribe();
    let mut poll = tokio::time::interval(Duration::from_millis(200));
    let mut ready = false;
    let startup = tokio::time::sleep(SHELL_STARTUP_LIMIT);
    tokio::pin!(startup);
    loop {
        tokio::select! {
            _ = until_stopped(&mut stop) => break,
            printed = shell.output.recv() => {
                let Some(bytes) = printed else { break };
                ready = true;
                if socket.send(Message::Binary(bytes.into())).await.is_err() {
                    break;
                }
            }
            () = &mut startup, if !ready => ready = true,
            received = socket.recv(), if ready => match received {
                Some(Ok(Message::Binary(bytes))) => {
                    if running.is_none() {
                        match permit(&app, task.as_deref()).await {
                            Ok(lock) => {
                                if bytes.iter().any(|byte| matches!(byte, b'\r' | b'\n')) {
                                    running = Some(Running::new(app.clone(), lock));
                                    poll.reset();
                                }
                            }
                            Err(error) => {
                                let notice = json!({"blocked": error.to_string()}).to_string();
                                if socket.send(Message::Text(notice.into())).await.is_err() {
                                    break;
                                }
                                continue;
                            }
                        }
                    }
                    if shell.input.send(bytes.to_vec()).is_err() {
                        break;
                    }
                }
                Some(Ok(Message::Text(message))) => {
                    if let Ok(wanted) = serde_json::from_str::<Resize>(message.as_str()) {
                        let _ = shell.master.resize(size(wanted.cols, wanted.rows));
                    }
                }
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                Some(Ok(Message::Close(_)) | Err(_)) | None => break,
            },
            _ = poll.tick() => {
                if running.is_some() && shell.foreground_job().is_none() {
                    running = None;
                }
            }
        }
    }
}
