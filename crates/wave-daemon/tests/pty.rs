#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use axum::{
    body::{Body, to_bytes},
    http::Request,
};
use futures::{SinkExt, StreamExt};
use std::{path::PathBuf, time::Duration};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async,
    tungstenite::{Error, Message, client::IntoClientRequest},
};
use tower::ServiceExt;
use wave_core::{
    domain::{State, Task, WorkspaceMode},
    store::Store,
    workspace::Lock,
};

const SESSION: &str = "fixture-session-0123456789abcdefghijklmnop";
type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

fn isolated(name: &str) -> bool {
    isolated_with_shell(name, None)
}

fn isolated_with_shell(name: &str, script: Option<&str>) -> bool {
    if std::env::var("WAVE_PTY_FIXTURE").is_ok() {
        return true;
    }
    let home = tempfile::tempdir().unwrap();
    let shell = script.map_or_else(
        || std::path::PathBuf::from("/bin/sh"),
        |script| {
            use std::os::unix::fs::PermissionsExt;
            let path = home.path().join("shell");
            std::fs::write(&path, script).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        },
    );
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture"])
        .env("WAVE_PTY_FIXTURE", "1")
        .env("SHELL", shell)
        .env("TERM_SESSION_ID", "outer-session")
        .env("HOME", home.path())
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    false
}

struct Server {
    root: tempfile::TempDir,
    port: u16,
    store: Store,
    app: axum::Router,
}

impl Server {
    async fn start() -> Self {
        let root = tempfile::tempdir().unwrap();
        std::process::Command::new("git")
            .args(["init", "--quiet"])
            .current_dir(root.path())
            .output()
            .unwrap();
        wave_core::project::init(root.path()).await.unwrap();
        std::fs::create_dir(root.path().join("sub")).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let app = wave_daemon::web::application(root.path().to_owned(), port, SESSION.into())
            .await
            .unwrap();
        let served = app.clone();
        tokio::spawn(async move { axum::serve(listener, served).await.unwrap() });
        let store = Store::open(root.path()).await.unwrap();
        Self {
            root,
            port,
            store,
            app,
        }
    }

    fn lock_path(&self) -> PathBuf {
        self.root.path().join(".waveos/locks/branch.lock")
    }

    async fn start_task(&self, id: &str) -> (u16, String) {
        let response = self
            .app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/tasks/{id}/run"))
                    .header("host", format!("127.0.0.1:{}", self.port))
                    .header("cookie", format!("waveos_session_{}={SESSION}", self.port))
                    .header("x-waveos-client", "web")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status().as_u16();
        let body = to_bytes(response.into_body(), 100_000).await.unwrap();
        (status, String::from_utf8_lossy(&body).into_owned())
    }

    async fn connect(&self, origin: Option<&str>, cookie: bool) -> Result<Socket, Error> {
        self.connect_to("", origin, cookie).await
    }

    async fn connect_to(
        &self,
        query: &str,
        origin: Option<&str>,
        cookie: bool,
    ) -> Result<Socket, Error> {
        let mut request = format!("ws://127.0.0.1:{}/api/terminal/pty{query}", self.port)
            .into_client_request()
            .unwrap();
        if let Some(origin) = origin {
            request
                .headers_mut()
                .insert("origin", origin.parse().unwrap());
        }
        if cookie {
            request.headers_mut().insert(
                "cookie",
                format!("waveos_session_{}={SESSION}", self.port)
                    .parse()
                    .unwrap(),
            );
        }
        connect_async(request).await.map(|(socket, _)| socket)
    }

    async fn open(&self) -> Socket {
        let origin = format!("http://127.0.0.1:{}", self.port);
        self.connect(Some(&origin), true).await.unwrap()
    }

    async fn activate_agent(&self) {
        let mut task = Task::new("TASK-BUSY".into(), "fixture".into(), 100, 100);
        task.state = State::InProgress;
        self.store.insert(&task).await.unwrap();
    }
}

fn status(result: Result<Socket, Error>) -> u16 {
    match result {
        Err(Error::Http(response)) => response.status().as_u16(),
        Ok(_) => 101,
        Err(error) => panic!("{error}"),
    }
}

async fn type_line(socket: &mut Socket, line: &str) {
    socket
        .send(Message::Binary(format!("{line}\r").into_bytes().into()))
        .await
        .unwrap();
}

async fn read_until(socket: &mut Socket, needle: &str) -> String {
    let mut seen = String::new();
    let found = tokio::time::timeout(Duration::from_secs(10), async {
        while let Some(Ok(message)) = socket.next().await {
            seen.push_str(&String::from_utf8_lossy(&message.into_data()));
            if seen.contains(needle) {
                return true;
            }
        }
        false
    })
    .await;
    assert!(matches!(found, Ok(true)), "missing {needle:?} in {seen:?}");
    seen
}

#[tokio::test]
async fn shell_keeps_its_directory_between_commands() {
    if !isolated("shell_keeps_its_directory_between_commands") {
        return;
    }
    let server = Server::start().await;
    let mut socket = server.open().await;
    type_line(&mut socket, "cd sub").await;
    type_line(&mut socket, "printf 'AT=%s:END\\n' \"$PWD\"").await;
    read_until(&mut socket, "/sub:END\r\n").await;
}

#[tokio::test]
async fn resize_changes_the_terminal_dimensions() {
    if !isolated("resize_changes_the_terminal_dimensions") {
        return;
    }
    let server = Server::start().await;
    let mut socket = server.open().await;
    socket
        .send(Message::Text(r#"{"cols":132,"rows":41}"#.into()))
        .await
        .unwrap();
    type_line(&mut socket, "stty size").await;
    read_until(&mut socket, "41 132").await;
}

#[tokio::test]
async fn foreign_origin_and_missing_session_are_refused() {
    if !isolated("foreign_origin_and_missing_session_are_refused") {
        return;
    }
    let server = Server::start().await;
    let own = format!("http://127.0.0.1:{}", server.port);
    assert_eq!(status(server.connect(None, true).await), 403);
    assert_eq!(
        status(server.connect(Some("http://127.0.0.1:1"), true).await),
        403
    );
    assert_eq!(status(server.connect(Some(&own), false).await), 401);
}

#[tokio::test]
async fn active_agents_block_opening_and_typing() {
    if !isolated("active_agents_block_opening_and_typing") {
        return;
    }
    let server = Server::start().await;
    let mut socket = server.open().await;
    server.activate_agent().await;
    type_line(&mut socket, "touch blocked.txt").await;
    read_until(&mut socket, "\"blocked\"").await;
    assert!(!server.root.path().join("blocked.txt").exists());
    let origin = format!("http://127.0.0.1:{}", server.port);
    assert_eq!(status(server.connect(Some(&origin), true).await), 409);
}

#[tokio::test]
async fn a_held_writer_lock_blocks_typing() {
    if !isolated("a_held_writer_lock_blocks_typing") {
        return;
    }
    let server = Server::start().await;
    let mut socket = server.open().await;
    let _lock = Lock::acquire(&server.lock_path()).unwrap();
    type_line(&mut socket, "touch blocked.txt").await;
    read_until(&mut socket, "\"blocked\"").await;
    assert!(!server.root.path().join("blocked.txt").exists());
}

#[tokio::test]
async fn writer_lock_is_held_only_while_a_command_runs() {
    if !isolated("writer_lock_is_held_only_while_a_command_runs") {
        return;
    }
    let server = Server::start().await;
    let mut socket = server.open().await;
    type_line(
        &mut socket,
        "printf 'GO%s\\n' NOW; sleep 2; printf 'DO%s\\n' NE",
    )
    .await;
    read_until(&mut socket, "GONOW").await;
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(Lock::acquire(&server.lock_path()).is_err());
    read_until(&mut socket, "DONE").await;
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(Lock::acquire(&server.lock_path()).is_ok());
}

#[tokio::test]
async fn writer_lock_is_held_when_the_shell_is_slow_to_start() {
    if !isolated_with_shell(
        "writer_lock_is_held_when_the_shell_is_slow_to_start",
        Some("#!/bin/sh\nsleep 1\nexec /bin/sh -i\n"),
    ) {
        return;
    }
    let server = Server::start().await;
    let mut socket = server.open().await;
    type_line(&mut socket, "printf 'GO%s\\n' NOW; sleep 2").await;
    read_until(&mut socket, "GONOW").await;
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(Lock::acquire(&server.lock_path()).is_err());
}

#[tokio::test]
async fn a_running_command_blocks_starting_an_agent() {
    if !isolated("a_running_command_blocks_starting_an_agent") {
        return;
    }
    let server = Server::start().await;
    let mut socket = server.open().await;
    type_line(&mut socket, "printf 'GO%s\\n' NOW; sleep 3").await;
    read_until(&mut socket, "GONOW").await;
    let (status, body) = server.start_task("TASK-MISSING").await;
    assert_eq!(status, 409, "{body}");
}

#[tokio::test]
async fn a_worktree_terminal_uses_the_writer_lock_of_its_task() {
    if !isolated("a_worktree_terminal_uses_the_writer_lock_of_its_task") {
        return;
    }
    let server = Server::start().await;
    let mut task = Task::new("TASK-LOCK".into(), "fixture".into(), 100, 100);
    task.mode = Some(WorkspaceMode::Worktree);
    task.workspace = Some(server.root.path().to_string_lossy().into_owned());
    server.store.insert(&task).await.unwrap();
    let _lock = Lock::acquire(
        &server
            .root
            .path()
            .join(".waveos/locks/worktree-TASK-LOCK.lock"),
    )
    .unwrap();
    let origin = format!("http://127.0.0.1:{}", server.port);
    let refused = server
        .connect_to("?task=TASK-LOCK", Some(&origin), true)
        .await;
    assert_eq!(status(refused), 409);
}

#[tokio::test]
async fn the_shell_does_not_inherit_the_outer_terminal_session() {
    if !isolated("the_shell_does_not_inherit_the_outer_terminal_session") {
        return;
    }
    let server = Server::start().await;
    let mut socket = server.open().await;
    type_line(
        &mut socket,
        "printf 'ENV=%s,%s:END\\n' \"$TERM_PROGRAM\" \"${TERM_SESSION_ID:-none}\"",
    )
    .await;
    read_until(&mut socket, "ENV=WaveOS,none:END").await;
}
