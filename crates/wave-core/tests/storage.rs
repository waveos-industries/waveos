#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use wave_core::{
    ErrorKind,
    domain::{State, Task},
    runs::{RunOutcome, RunService, RunStatus},
    store::Store,
};

async fn run_fixture(root: &std::path::Path) -> (Store, RunService) {
    let store = Store::open(root).await.unwrap();
    store
        .insert(&Task::new("TASK-1".into(), "test".into(), 100, 100))
        .await
        .unwrap();
    let runs = RunService::new(store.clone());
    (store, runs)
}

#[tokio::test]
async fn reservations_prevent_concurrent_overspend() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).await.unwrap();
    store
        .insert(&Task::new("TASK-1".into(), "test".into(), 100, 100))
        .await
        .unwrap();
    assert!(store.reserve("TASK-1", 60, 60).await.is_ok());
    assert!(store.reserve("TASK-1", 60, 60).await.is_err());
}

#[tokio::test]
async fn task_state_survives_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).await.unwrap();
    store
        .insert(&Task::new("TASK-1".into(), "test".into(), 100, 100))
        .await
        .unwrap();
    store
        .transition("TASK-1", State::Slicing, None)
        .await
        .unwrap();
    store.close().await;
    let reopened = Store::open(dir.path()).await.unwrap();
    assert_eq!(reopened.get("TASK-1").await.unwrap().state, State::Slicing);
}

#[tokio::test]
async fn settlement_releases_unused_reservation() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).await.unwrap();
    store
        .insert(&Task::new("TASK-1".into(), "test".into(), 100, 100))
        .await
        .unwrap();
    store.reserve("TASK-1", 80, 80).await.unwrap();
    store.settle("TASK-1", 30, 30).await.unwrap();
    assert!(store.reserve("TASK-1", 70, 70).await.is_ok());
}

#[tokio::test]
async fn settlement_cannot_charge_twice() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).await.unwrap();
    store
        .insert(&Task::new("TASK-1".into(), "test".into(), 100, 100))
        .await
        .unwrap();
    store.reserve("TASK-1", 80, 80).await.unwrap();
    store.settle("TASK-1", 30, 30).await.unwrap();
    assert!(store.settle("TASK-1", 30, 30).await.is_err());
    assert_eq!(store.get("TASK-1").await.unwrap().spent_micros, 30);
}

#[tokio::test]
async fn baseline_lookup_matches_only_the_exact_phase_and_command() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).await.unwrap();
    let command = vec![
        "cargo".to_owned(),
        "test".to_owned(),
        "naïve \"quoted\"".to_owned(),
    ];
    let evidence = |phase: &str, command: Vec<String>| wave_core::domain::Evidence {
        task_id: "TASK-1".into(),
        attempt: 0,
        phase: phase.into(),
        command,
        cwd: ".".into(),
        exit_code: Some(1),
        output: String::new(),
        fingerprint: String::new(),
    };
    store
        .record("TASK-1", "agent_chunk", &"noise")
        .await
        .unwrap();
    store
        .evidence(&evidence("after", command.clone()))
        .await
        .unwrap();
    store
        .evidence(&evidence("before", vec!["cargo".into()]))
        .await
        .unwrap();
    assert!(
        !store
            .has_evidence("TASK-1", "before", &command)
            .await
            .unwrap()
    );
    store
        .evidence(&evidence("before", command.clone()))
        .await
        .unwrap();
    assert!(
        store
            .has_evidence("TASK-1", "before", &command)
            .await
            .unwrap()
    );
    assert!(
        !store
            .has_evidence("TASK-2", "before", &command)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn task_event_queries_use_the_task_index() {
    use sqlx::{Connection, Row, sqlite::SqliteConnection};
    let dir = tempfile::tempdir().unwrap();
    Store::open(dir.path()).await.unwrap().close().await;
    let mut connection = SqliteConnection::connect(&format!(
        "sqlite://{}?mode=ro",
        dir.path().join(".waveos/state.db").display()
    ))
    .await
    .unwrap();
    let plan: Vec<String> = sqlx::query(
        "EXPLAIN QUERY PLAN SELECT seq, kind, payload FROM events WHERE task_id = 'TASK-1' ORDER BY seq",
    )
    .fetch_all(&mut connection)
    .await
    .unwrap()
    .iter()
    .map(|row| row.get::<String, _>("detail"))
    .collect();
    assert!(
        plan.iter().any(|detail| detail.contains("idx_events_task")),
        "{plan:?}"
    );
    connection.close().await.unwrap();
}

#[tokio::test]
async fn active_task_lookup_matches_only_running_states() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::open(root.path()).await.unwrap();
    assert!(!store.any_active().await.unwrap());
    store
        .insert(&Task::new("TASK-1".into(), "test".into(), 100, 100))
        .await
        .unwrap();
    assert!(!store.any_active().await.unwrap());
    for (state, active) in [
        (State::Slicing, true),
        (State::Routing, true),
        (State::InProgress, true),
        (State::Verifying, true),
        (State::Done, false),
    ] {
        store.transition("TASK-1", state, None).await.unwrap();
        assert_eq!(store.any_active().await.unwrap(), active, "{state:?}");
        assert_eq!(
            store.active_ids().await.unwrap(),
            if active {
                vec!["TASK-1".to_owned()]
            } else {
                Vec::new()
            },
            "{state:?}"
        );
    }
    store
        .insert(&Task::new("TASK-2".into(), "test".into(), 100, 100))
        .await
        .unwrap();
    store
        .transition("TASK-2", State::Canceled, None)
        .await
        .unwrap();
    assert!(!store.any_active().await.unwrap());
}

#[tokio::test]
async fn duplicate_start_returns_same_run() {
    let dir = tempfile::tempdir().unwrap();
    let (_, runs) = run_fixture(dir.path()).await;
    let other = RunService::new(Store::open(dir.path()).await.unwrap());
    let (first, second) = tokio::join!(
        runs.start("TASK-1", "request-1"),
        other.start("TASK-1", "request-1")
    );
    let first = first.unwrap();
    assert_eq!(first.id, second.unwrap().id);
    assert_eq!(first.task_id, "TASK-1");
    assert_eq!(first.profile_id, "default");
    assert_eq!(first.status, RunStatus::Active);
    assert_eq!(first.outcome, None);
}

#[tokio::test]
async fn concurrent_distinct_starts_permit_one_active_run() {
    let dir = tempfile::tempdir().unwrap();
    let (_, runs) = run_fixture(dir.path()).await;
    let other = RunService::new(Store::open(dir.path()).await.unwrap());
    let (first, second) = tokio::join!(
        runs.start("TASK-1", "request-1"),
        other.start("TASK-1", "request-2")
    );
    let rejected = match (first, second) {
        (Ok(_), Err(error)) | (Err(error), Ok(_)) => error,
        results => panic!("expected exactly one active run: {results:?}"),
    };
    assert_eq!(rejected.kind(), ErrorKind::Conflict);
}

#[tokio::test]
async fn finished_run_history_cannot_be_overwritten() {
    use sqlx::{Connection, sqlite::SqliteConnection};
    let dir = tempfile::tempdir().unwrap();
    let (_, runs) = run_fixture(dir.path()).await;
    let first = runs.start("TASK-1", "request-1").await.unwrap();
    runs.finish(&first.id, RunOutcome::Failed).await.unwrap();
    let repeated = runs.finish(&first.id, RunOutcome::Done).await.unwrap_err();
    assert_eq!(repeated.kind(), ErrorKind::Conflict);
    let mut connection = SqliteConnection::connect(&format!(
        "sqlite://{}",
        dir.path().join(".waveos/state.db").display()
    ))
    .await
    .unwrap();
    assert!(
        sqlx::query("UPDATE runs SET outcome = 'done'")
            .execute(&mut connection)
            .await
            .is_err()
    );
    connection.close().await.unwrap();
    let second = runs.start("TASK-1", "request-2").await.unwrap();
    assert_ne!(second.id, first.id);
    let replayed = runs.start("TASK-1", "request-1").await.unwrap();
    assert_eq!(replayed.id, first.id);
    assert_eq!(replayed.status, RunStatus::Finished);
    assert_eq!(replayed.outcome, Some(RunOutcome::Failed));
    assert!(replayed.finished_at.is_some());
}

#[tokio::test]
async fn runs_follow_the_lifetime_of_their_task() {
    let dir = tempfile::tempdir().unwrap();
    let (store, runs) = run_fixture(dir.path()).await;
    let unknown = runs.start("TASK-9", "request-1").await.unwrap_err();
    assert_eq!(unknown.kind(), ErrorKind::NotFound);
    let run = runs.start("TASK-1", "request-1").await.unwrap();
    store.delete_task("TASK-1").await.unwrap();
    assert_eq!(
        runs.get(&run.id).await.unwrap_err().kind(),
        ErrorKind::NotFound
    );
}

#[tokio::test]
async fn upgraded_legacy_database_keeps_tasks_and_accepts_runs() {
    use sqlx::{Connection, sqlite::SqliteConnection};
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".waveos")).unwrap();
    let mut connection = SqliteConnection::connect(&format!(
        "sqlite://{}?mode=rwc",
        dir.path().join(".waveos/state.db").display()
    ))
    .await
    .unwrap();
    for migration in [
        include_str!("../src/migrations/001_base.sql"),
        include_str!("../src/migrations/002_profiles.sql"),
        include_str!("../src/migrations/003_extensions.sql"),
        include_str!("../src/migrations/004_marketplace.sql"),
        include_str!("../src/migrations/005_events_task_index.sql"),
    ] {
        sqlx::query(migration)
            .execute(&mut connection)
            .await
            .unwrap();
    }
    let mut task = Task::new("TASK-1".into(), "legacy".into(), 100, 100);
    task.spent_micros = 40;
    sqlx::query("INSERT INTO tasks (id, payload) VALUES ('TASK-1', ?)")
        .bind(serde_json::to_string(&task).unwrap())
        .execute(&mut connection)
        .await
        .unwrap();
    sqlx::query("PRAGMA user_version = 5")
        .execute(&mut connection)
        .await
        .unwrap();
    connection.close().await.unwrap();
    let store = Store::open(dir.path()).await.unwrap();
    assert_eq!(store.get("TASK-1").await.unwrap().spent_micros, 40);
    let run = RunService::new(store)
        .start("TASK-1", "request-1")
        .await
        .unwrap();
    assert_eq!(run.task_id, "TASK-1");
}

#[tokio::test]
async fn activity_lists_live_events_from_the_given_instant() {
    let dir = tempfile::tempdir().unwrap();
    let (store, _) = run_fixture(dir.path()).await;
    store
        .record("TASK-1", "user_message", &"first")
        .await
        .unwrap();
    store
        .record("TASK-1", "user_message", &"second")
        .await
        .unwrap();
    let last = store.events("TASK-1").await.unwrap()[1]["seq"]
        .as_i64()
        .unwrap();
    wave_core::rewind::rewind(&store, "TASK-1", last)
        .await
        .unwrap();

    let activity = store.activity("2000-01-01T00:00:00Z").await.unwrap();
    let kinds: Vec<_> = activity["TASK-1"]
        .as_array()
        .unwrap()
        .iter()
        .map(|event| event["kind"].as_str().unwrap())
        .filter(|kind| *kind == "user_message")
        .collect();
    assert_eq!(kinds, ["user_message"]);
    assert!(activity["TASK-1"][0]["at"].is_string());
    assert_eq!(
        store.activity("2999-01-01T00:00:00Z").await.unwrap(),
        serde_json::json!({})
    );
}

#[tokio::test]
async fn daily_spend_sums_usage_from_the_given_instant() {
    let dir = tempfile::tempdir().unwrap();
    let (store, runs) = run_fixture(dir.path()).await;
    runs.start("TASK-1", "request-1").await.unwrap();
    for _ in 0..2 {
        store.reserve("TASK-1", 40, 40).await.unwrap();
        store.settle("TASK-1", 20, 10).await.unwrap();
    }

    let spend = store.daily_spend("2000-01-01T00:00:00Z").await.unwrap();
    assert_eq!(spend.as_array().unwrap().len(), 1);
    assert_eq!(spend[0]["cost_micros"], 40);
    assert_eq!(spend[0]["tokens"], 20);
    assert_eq!(spend[0]["day"].as_str().unwrap().len(), 10);
    assert_eq!(
        store.daily_spend("2999-01-01T00:00:00Z").await.unwrap(),
        serde_json::json!([])
    );
}
