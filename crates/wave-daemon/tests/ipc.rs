#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use serde_json::json;
use std::{path::Path, time::Duration};
use wave_core::{config::Config, ipc, project};

async fn wait_for_socket(root: &Path, mut finished: impl FnMut() -> bool) {
    let socket = ipc::socket_path(root).unwrap();
    for _ in 0..1000 {
        if socket.exists() {
            return;
        }
        assert!(!finished(), "daemon exited before creating its socket");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("daemon socket {} did not appear", socket.display());
}

async fn git_project(root: &Path) {
    std::process::Command::new("git")
        .args(["init", "--quiet"])
        .current_dir(root)
        .status()
        .unwrap();
    project::init(root).await.unwrap();
}

#[tokio::test]
#[ignore = "requires an environment that permits binding Unix sockets"]
async fn daemon_serves_status_and_stops_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    std::process::Command::new("git")
        .args(["init", "--quiet"])
        .current_dir(dir.path())
        .status()
        .unwrap();
    project::init(dir.path()).await.unwrap();
    let root = dir.path().to_owned();
    let daemon = tokio::spawn(wave_daemon::serve(root.clone(), Config::default()));
    wait_for_socket(&root, || daemon.is_finished()).await;
    if daemon.is_finished() {
        panic!("daemon exited early: {:?}", daemon.await);
    }
    let response = ipc::request(&root, json!({"method":"status"}))
        .await
        .unwrap();
    assert_eq!(response["ok"], true);
    ipc::request(&root, json!({"method":"shutdown"}))
        .await
        .unwrap();
    daemon.await.unwrap().unwrap();
    assert!(!root.join(".waveos/daemon.sock").exists());
}

#[tokio::test]
#[ignore = "requires an environment that permits binding Unix sockets"]
async fn daemon_runs_due_automations_without_the_web_server() {
    let dir = tempfile::tempdir().unwrap();
    std::process::Command::new("git")
        .args(["init", "--quiet"])
        .current_dir(dir.path())
        .status()
        .unwrap();
    project::init(dir.path()).await.unwrap();
    let root = dir.path().to_owned();
    let store = wave_core::store::Store::open(&root).await.unwrap();
    let mut template = wave_core::domain::Task::new("TEMPLATE".into(), "fixture".into(), 100, 100);
    template.verify = vec!["true".into()];
    store.insert(&template).await.unwrap();
    store
        .put_document(
            "schedules",
            "nightly",
            &json!({"id":"nightly","title":"Nightly","task_id":"TEMPLATE","interval_secs":60,"enabled":true,"max_runs":1,"remaining_micros":100,"runs":0,"next_run":0,"last_error":null}),
        )
        .await
        .unwrap();
    let automations = wave_core::automations::AutomationService::new(root.clone(), store.clone());
    let daemon = tokio::spawn(wave_daemon::serve(root.clone(), Config::default()));
    let mut firings = Vec::new();
    for _ in 0..500 {
        firings = automations.firings("nightly").await.unwrap();
        if firings
            .first()
            .is_some_and(|firing| firing.started_at.is_some())
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(firings.len(), 1);
    assert!(firings[0].started_at.is_some());
    assert!(firings[0].target_id.is_some());
    ipc::request(&root, json!({"method":"shutdown"}))
        .await
        .unwrap();
    daemon.await.unwrap().unwrap();
}

#[tokio::test]
#[ignore = "requires an environment that permits binding Unix sockets"]
async fn daemon_serves_projects_whose_socket_path_would_be_too_long() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir
        .path()
        .join("a-project-directory-with-a-long-name".repeat(3));
    std::fs::create_dir(&root).unwrap();
    git_project(&root).await;
    let root = root.canonicalize().unwrap();
    assert!(root.join(".waveos/daemon.sock").as_os_str().len() > 104);
    let daemon = tokio::spawn(wave_daemon::serve(root.clone(), Config::default()));
    wait_for_socket(&root, || daemon.is_finished()).await;
    let response = ipc::ping(&root).await.unwrap();
    assert_eq!(response["version"], env!("CARGO_PKG_VERSION"));
    ipc::request(&root, json!({"method":"shutdown"}))
        .await
        .unwrap();
    daemon.await.unwrap().unwrap();
    assert!(!ipc::socket_path(&root).unwrap().exists());
}

#[tokio::test]
#[ignore = "requires an environment that permits binding Unix sockets"]
async fn a_daemon_of_another_version_is_reported_instead_of_used() {
    let dir = tempfile::tempdir().unwrap();
    git_project(dir.path()).await;
    let root = dir.path().canonicalize().unwrap();
    let listener = tokio::net::UnixListener::bind(ipc::socket_path(&root).unwrap()).unwrap();
    let fake = tokio::spawn(async move {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        let (stream, _) = listener.accept().await.unwrap();
        let (read, mut write) = stream.into_split();
        let mut line = String::new();
        BufReader::new(read).read_line(&mut line).await.unwrap();
        write
            .write_all(b"{\"ok\":true,\"version\":\"0.0.1-old\"}\n")
            .await
            .unwrap();
        line
    });
    let error = ipc::ping(&root).await.unwrap_err();
    assert!(matches!(error, wave_core::Error::Conflict(_)));
    assert!(error.to_string().contains("0.0.1-old"));
    assert!(fake.await.unwrap().contains("ping"));
}

#[tokio::test]
#[ignore = "requires an environment that permits binding Unix sockets"]
async fn closing_the_terminal_shuts_the_daemon_down_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    git_project(dir.path()).await;
    let root = dir.path().canonicalize().unwrap();
    let mut daemon = std::process::Command::new(env!("CARGO_BIN_EXE_wave-daemon"))
        .arg("--root")
        .arg(&root)
        .stdin(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let pid = daemon.id().to_string();
    wait_for_socket(&root, || daemon.try_wait().unwrap().is_some()).await;
    assert!(
        std::process::Command::new("/bin/kill")
            .args(["-HUP", &pid])
            .status()
            .unwrap()
            .success()
    );
    let mut status = None;
    for _ in 0..1000 {
        status = daemon.try_wait().unwrap();
        if status.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let Some(status) = status else {
        daemon.kill().unwrap();
        panic!("daemon ignored SIGHUP");
    };
    assert!(status.success(), "{status}");
    assert!(!ipc::socket_path(&root).unwrap().exists());
}
