#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use serde_json::json;
use wave_core::{config::Config, ipc, project};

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
    for _ in 0..100 {
        if root.join(".waveos/daemon.sock").exists() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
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
