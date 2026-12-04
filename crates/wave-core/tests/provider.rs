#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use wave_core::provider::{Completion, apply_changes};

#[test]
fn provider_cannot_write_outside_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let completion: Completion = serde_json::from_value(
        serde_json::json!({"summary":"test", "files":[{"path":"../escape", "content":"bad"}]}),
    )
    .unwrap();
    assert!(apply_changes(dir.path(), &completion).is_err());
}

#[test]
fn provider_changes_are_preflighted_before_writing() {
    let dir = tempfile::tempdir().unwrap();
    let completion: Completion = serde_json::from_value(serde_json::json!({"summary":"test", "files":[{"path":"ok.txt", "content":"good"},{"path":".git/config", "content":"bad"}]})).unwrap();
    assert!(apply_changes(dir.path(), &completion).is_err());
    assert!(!dir.path().join("ok.txt").exists());
}

#[test]
fn provider_creates_files_in_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let completion: Completion = serde_json::from_value(
        serde_json::json!({"summary":"test", "files":[{"path":"src/app.txt", "content":"hello"}]}),
    )
    .unwrap();
    apply_changes(dir.path(), &completion).unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.path().join("src/app.txt")).unwrap(),
        "hello"
    );
}

#[cfg(unix)]
#[test]
fn provider_rejects_symlinked_parent() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("linked")).unwrap();
    let completion: Completion = serde_json::from_value(
        serde_json::json!({"summary":"test","files":[{"path":"linked/escape","content":"bad"}]}),
    )
    .unwrap();
    assert!(apply_changes(dir.path(), &completion).is_err());
    assert!(!outside.path().join("escape").exists());
}

#[tokio::test]
async fn api_budget_is_checked_before_network() {
    let dir = tempfile::tempdir().unwrap();
    let store = wave_core::store::Store::open(dir.path()).await.unwrap();
    store
        .insert(&wave_core::domain::Task::new(
            "TASK-1".into(),
            "test".into(),
            1,
            10,
        ))
        .await
        .unwrap();
    let model = wave_core::config::Model {
        transport: wave_core::config::Transport::Openai,
        name: "fixture".into(),
        endpoint: "http://127.0.0.1:9/chat/completions".into(),
        input_micros_per_million: 1_000_000,
        output_micros_per_million: 1_000_000,
        ..Default::default()
    };
    let result = wave_core::provider::complete(
        &store,
        "TASK-1",
        &model,
        "system",
        "prompt",
        std::time::Duration::from_secs(1),
    )
    .await;
    assert!(result.unwrap_err().to_string().contains("Budget exhausted"));
    assert_eq!(store.get("TASK-1").await.unwrap().spent_micros, 0);
}

#[test]
fn conflicting_file_and_directory_changes_do_not_modify_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let completion:Completion=serde_json::from_value(serde_json::json!({"summary":"test","files":[{"path":"src","content":"bad"},{"path":"src/app.rs","content":"bad"}]})).unwrap();
    assert!(apply_changes(dir.path(), &completion).is_err());
    assert!(!dir.path().join("src").exists());
}

#[cfg(unix)]
#[test]
fn parent_creation_failure_restores_earlier_file_changes() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("existing.txt"), "original").unwrap();
    let protected = dir.path().join("protected");
    std::fs::create_dir(&protected).unwrap();
    std::fs::set_permissions(&protected, std::fs::Permissions::from_mode(0o500)).unwrap();
    let completion: Completion = serde_json::from_value(serde_json::json!({"summary":"test","files":[{"path":"existing.txt","content":"changed"},{"path":"protected/new/file.txt","content":"new"}]})).unwrap();
    let result = apply_changes(dir.path(), &completion);
    std::fs::set_permissions(&protected, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(result.is_err());
    assert_eq!(
        std::fs::read_to_string(dir.path().join("existing.txt")).unwrap(),
        "original"
    );
}
