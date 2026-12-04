#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use tower::ServiceExt;

async fn app() -> (tempfile::TempDir, axum::Router) {
    let root = tempfile::tempdir().unwrap();
    std::process::Command::new("git")
        .args(["init", "--quiet"])
        .current_dir(root.path())
        .output()
        .unwrap();
    wave_core::project::init(root.path()).await.unwrap();
    let app = wave_daemon::web::application(root.path().to_owned(), 4321)
        .await
        .unwrap();
    (root, app)
}

#[tokio::test]
async fn serves_application_and_real_empty_snapshot() {
    let (_root, app) = app().await;
    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/snapshot")
                .header("host", "127.0.0.1:4321")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let data: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 2_000_000).await.unwrap()).unwrap();
    assert_eq!(data["tasks"], serde_json::json!([]));
    assert_eq!(data["version"], "0.1.0");
}

#[tokio::test]
async fn rejects_cross_origin_mutations_and_dns_rebinding() {
    let (_root, app) = app().await;
    for (host, origin, client) in [
        ("evil.example:4321", "http://evil.example:4321", "web"),
        ("127.0.0.1:4321", "https://evil.example", "web"),
        ("127.0.0.1:4321", "http://127.0.0.1:4321", ""),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/tasks")
                    .header("host", host)
                    .header("origin", origin)
                    .header("x-waveos-client", client)
                    .header("content-type", "application/json")
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
}

#[tokio::test]
async fn creates_task_with_user_selected_verification() {
    let (root, app) = app().await;
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/tasks")
                .header("host", "127.0.0.1:4321")
                .header("x-waveos-client", "web")
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"title":"Implementar soma","verify":["cargo","test"],"mode":"worktree"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let store = wave_core::store::Store::open(root.path()).await.unwrap();
    assert_eq!(store.list().await.unwrap()[0].verify, vec!["cargo", "test"]);
}

#[tokio::test]
async fn file_api_refuses_private_environment_files() {
    let (root, app) = app().await;
    std::fs::write(root.path().join(".env"), "fixture-value").unwrap();
    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/file?path=.env")
                .header("host", "127.0.0.1:4321")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn diff_excludes_private_files_even_when_git_tracks_them() {
    let (root, app) = app().await;
    std::fs::write(root.path().join(".env"), "fixture-original").unwrap();
    std::fs::write(root.path().join("code.txt"), "before").unwrap();
    for args in [
        vec!["add", ".env", "code.txt"],
        vec![
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "-m",
            "initial",
        ],
    ] {
        assert!(
            std::process::Command::new("git")
                .args(args)
                .current_dir(root.path())
                .output()
                .unwrap()
                .status
                .success()
        );
    }
    std::fs::write(root.path().join(".env"), "fixture-private-change").unwrap();
    std::fs::write(root.path().join("code.txt"), "after").unwrap();
    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/diff")
                .header("host", "127.0.0.1:4321")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let bytes = to_bytes(response.into_body(), 2_000_000).await.unwrap();
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(text.contains("after"));
    assert!(!text.contains("fixture-private-change"));
}

#[tokio::test]
async fn terminal_uses_the_same_writer_lock_as_a_worktree_agent() {
    let (root, app) = app().await;
    let store = wave_core::store::Store::open(root.path()).await.unwrap();
    let mut task = wave_core::domain::Task::new("TASK-LOCK".into(), "fixture".into(), 100, 100);
    task.mode = Some("worktree".into());
    task.workspace = Some(root.path().to_string_lossy().into_owned());
    store.insert(&task).await.unwrap();
    let _lock = wave_core::workspace::Lock::acquire(
        &root.path().join(".waveos/locks/worktree-TASK-LOCK.lock"),
    )
    .unwrap();
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/terminal")
                .header("host", "127.0.0.1:4321")
                .header("x-waveos-client", "web")
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"command":"printf should-not-run","task":"TASK-LOCK"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert!(store.documents("terminal").await.unwrap().is_empty());
}

#[tokio::test]
async fn task_archival_preserves_workspace_files_and_accounting() {
    let (root, app) = app().await;
    std::fs::write(root.path().join("preserved.txt"), "keep").unwrap();
    let store = wave_core::store::Store::open(root.path()).await.unwrap();
    let mut task = wave_core::domain::Task::new("TASK-DELETE".into(), "fixture".into(), 100, 100);
    task.state = wave_core::domain::State::Canceled;
    store.insert(&task).await.unwrap();
    let response = app
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/api/tasks/TASK-DELETE")
                .header("host", "127.0.0.1:4321")
                .header("x-waveos-client", "web")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(store.get("TASK-DELETE").await.unwrap().archived);
    assert_eq!(
        std::fs::read_to_string(root.path().join("preserved.txt")).unwrap(),
        "keep"
    );
}

#[tokio::test]
async fn pausing_a_schedule_preserves_its_current_budget_and_run_count() {
    let (root, app) = app().await;
    let store = wave_core::store::Store::open(root.path()).await.unwrap();
    store.put_document("schedules","SCHEDULE",&serde_json::json!({"id":"SCHEDULE","title":"fixture","task_id":"TASK-1","interval_secs":60,"enabled":true,"max_runs":3,"remaining_micros":42,"runs":2,"next_run":0,"last_error":null})).await.unwrap();
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/schedules/SCHEDULE/toggle")
                .header("host", "127.0.0.1:4321")
                .header("x-waveos-client", "web")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"enabled":false}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let value = store
        .document("schedules", "SCHEDULE")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(value["remaining_micros"], 42);
    assert_eq!(value["runs"], 2);
    assert_eq!(value["enabled"], false);
}
