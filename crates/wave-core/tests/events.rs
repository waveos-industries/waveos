#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use sqlx::{Connection, SqliteConnection};
use wave_core::{
    contracts::{Health, Phase, SnapshotService, Waiting, project_loop_state, project_run_state},
    domain::{State, Task},
    events::{EventScope, EventStore, MAX_EVENT_PAGE},
    loops::{LoopOutcome, LoopStatus},
    runs::{RunOutcome, RunService, RunStatus},
    store::Store,
};

#[test]
fn projections_keep_health_waiting_and_outcome_apart() {
    let quiet = project_run_state(
        RunStatus::Active,
        None,
        State::InProgress,
        false,
        Some((2_000, true)),
        1_000,
    );
    assert_eq!(
        (quiet.phase, quiet.health),
        (Phase::Active, Some(Health::Quiet))
    );
    assert_eq!(quiet.outcome, None);
    let expired = project_run_state(
        RunStatus::Active,
        None,
        State::InProgress,
        false,
        Some((500, false)),
        1_000,
    );
    assert_eq!(expired.health, Some(Health::LeaseExpired));
    let approval = project_run_state(
        RunStatus::Finished,
        Some(RunOutcome::Failed),
        State::NeedsYou,
        true,
        None,
        1_000,
    );
    assert_eq!(approval.phase, Phase::Waiting);
    assert_eq!(approval.waiting_on, Some(Waiting::Approval));
    assert_eq!(approval.outcome, None);
    let canceled = project_run_state(
        RunStatus::Finished,
        Some(RunOutcome::Canceled),
        State::Canceled,
        false,
        None,
        1_000,
    );
    assert_eq!(canceled.outcome.as_deref(), Some("canceled"));
    let review = project_loop_state(LoopStatus::Waiting, None);
    assert_eq!(review.waiting_on, Some(Waiting::Review));
    let exhausted = project_loop_state(LoopStatus::Finished, Some(LoopOutcome::Exhausted));
    assert_eq!(exhausted.outcome.as_deref(), Some("exhausted"));
}

#[tokio::test]
async fn events_commit_with_state_and_survive_restart_without_gaps() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).await.unwrap();
    let events = EventStore::new(store.clone());
    let snapshots = SnapshotService::new(store.clone());
    let scope = EventScope::profile("default");
    let start = snapshots.read(&scope, 0).await.unwrap();
    assert_eq!((start.cursor, start.runs.len()), (0, 0));

    let task = Task::new("TASK-1".into(), "fixture".into(), 100, 100);
    store.insert(&task).await.unwrap();
    let before = snapshots.read(&scope, 0).await.unwrap();
    let run = RunService::new(store.clone())
        .start("TASK-1", "first")
        .await
        .unwrap();
    let page = events.read(&scope, Some(before.cursor), 10).await.unwrap();
    assert!(!page.resync_required);
    assert_eq!(page.events.len(), 1);
    let event = &page.events[0];
    assert_eq!(
        (event.kind.as_str(), event.schema_version),
        ("run.started", 1)
    );
    assert_eq!(
        (event.entity.kind.as_str(), &event.entity.id),
        ("run", &run.id)
    );
    assert_eq!(event.sequence, page.cursor);

    let url = format!("sqlite://{}", dir.path().join(".waveos/state.db").display());
    let mut raw = SqliteConnection::connect(&url).await.unwrap();
    let mut tx = raw.begin().await.unwrap();
    sqlx::query("UPDATE runs SET status = 'finished', outcome = 'done', finished_at = CURRENT_TIMESTAMP WHERE id = ?")
        .bind(&run.id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    assert!(
        events
            .read(&scope, Some(page.cursor), 10)
            .await
            .unwrap()
            .events
            .is_empty()
    );
    assert!(store.transition("TASK-1", State::Done, None).await.is_err());
    assert_eq!(snapshots.read(&scope, 0).await.unwrap().cursor, page.cursor);

    store.close().await;
    let store = Store::open(dir.path()).await.unwrap();
    let events = EventStore::new(store.clone());
    let all = events.read(&scope, None, MAX_EVENT_PAGE + 1).await.unwrap();
    assert_eq!(all.events.len(), 2);
    let again = SnapshotService::new(store.clone())
        .read(&scope, 0)
        .await
        .unwrap();
    assert_eq!(again.runs[0].id, run.id);
    assert_eq!(again.runs[0].links.task_id.as_deref(), Some("TASK-1"));
    let first = events.read(&scope, None, 1).await.unwrap();
    assert_eq!((first.events.len(), first.has_more), (1, true));

    assert!(
        events
            .read(&scope, Some(99), 10)
            .await
            .unwrap()
            .resync_required
    );
    sqlx::query("DELETE FROM domain_events WHERE sequence = 1")
        .execute(&mut raw)
        .await
        .unwrap();
    let expired = events.read(&scope, Some(0), 10).await.unwrap();
    assert!(expired.resync_required && expired.events.is_empty());
    let other = events
        .read(&EventScope::profile("work"), Some(1), 10)
        .await
        .unwrap();
    assert!(other.events.is_empty() && !other.resync_required);
}

#[test]
fn shared_contract_fixture_matches_the_rust_types() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../docs/api/fixtures/agent-platform.json"
    ))
    .unwrap();
    let overview: wave_core::contracts::VersionedSnapshot =
        serde_json::from_value(fixture["overview"].clone()).unwrap();
    assert_eq!(serde_json::to_value(overview).unwrap(), fixture["overview"]);
    let page: wave_core::events::EventPage =
        serde_json::from_value(fixture["page"].clone()).unwrap();
    assert_eq!(serde_json::to_value(page).unwrap(), fixture["page"]);
}
