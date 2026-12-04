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
