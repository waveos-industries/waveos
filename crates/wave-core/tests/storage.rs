#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use wave_core::{
    domain::{State, Task},
    store::Store,
};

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
