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
