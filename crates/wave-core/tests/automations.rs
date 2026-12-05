#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use serde_json::json;
use wave_core::{
    ErrorKind,
    automations::{
        AutomationService, DeliveryStatus, FiringStatus, GithubDelivery, Schedule, Target,
        verify_github,
    },
    domain::{State, Task},
    store::Store,
};

const NOW: u64 = 1_000_000;

async fn fixture() -> (tempfile::TempDir, Store, AutomationService) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).await.unwrap();
    let mut template = Task::new("TEMPLATE".into(), "fixture".into(), 100, 100);
    template.verify = vec!["true".into()];
    store.insert(&template).await.unwrap();
    let service = AutomationService::new(dir.path().to_owned(), store.clone());
    (dir, store, service)
}

async fn schedule(store: &Store, value: serde_json::Value) {
    let mut document = json!({"id":"nightly","title":"Nightly","task_id":"TEMPLATE","interval_secs":60,"enabled":true,"max_runs":5,"remaining_micros":250,"runs":2,"next_run":NOW,"last_error":null});
    for (key, entry) in value.as_object().unwrap() {
        document[key] = entry.clone();
    }
    store
        .put_document("schedules", "nightly", &document)
        .await
        .unwrap();
}

async fn current(store: &Store) -> Schedule {
    serde_json::from_value(
        store
            .document("schedules", "nightly")
            .await
            .unwrap()
            .unwrap(),
    )
    .unwrap()
}

#[tokio::test]
async fn existing_schedules_keep_their_limits_and_claim_once() {
    let (dir, store, service) = fixture().await;
    schedule(&store, json!({})).await;
    let other = AutomationService::new(
        dir.path().to_owned(),
        Store::open(dir.path()).await.unwrap(),
    );
    let late = NOW + 600;
    let (first, second) = tokio::join!(service.tick(late), other.tick(late));
    let mut fired = first.unwrap();
    fired.extend(second.unwrap());
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].status, FiringStatus::Pending);
    assert_eq!((fired[0].scheduled_at, fired[0].missed), (NOW, 10));
    let after = current(&store).await;
    assert_eq!((after.runs, after.remaining_micros), (3, 150));
    assert_eq!(after.next_run, late + 60);
    assert!(service.tick(late).await.unwrap().is_empty());
}

#[tokio::test]
async fn a_restart_reuses_the_same_request_and_target() {
    let (dir, store, service) = fixture().await;
    schedule(&store, json!({})).await;
    let firing = service.tick(NOW).await.unwrap().remove(0);
    let first = service.dispatch(&firing.id).await.unwrap();
    let restarted = AutomationService::new(dir.path().to_owned(), store.clone());
    let pending = restarted.pending(NOW).await.unwrap();
    assert_eq!(pending[0].id, firing.id);
    let again = restarted.dispatch(&firing.id).await.unwrap();
    assert_eq!(first.target, again.target);
    assert_eq!(first.firing.request_id, again.firing.request_id);
    assert_eq!(store.list().await.unwrap().len(), 2);
    let Target::Task(task) = first.target else {
        panic!("expected a task target");
    };
    store.transition(&task, State::Slicing, None).await.unwrap();
    assert!(restarted.pending(NOW).await.unwrap().is_empty());
    let history = restarted.firings("nightly").await.unwrap();
    assert_eq!(history[0].status, FiringStatus::Dispatched);
}

#[tokio::test]
async fn pre_dispatch_failures_stop_at_three_attempts_and_refund() {
    let (_dir, store, service) = fixture().await;
    schedule(&store, json!({})).await;
    let firing = service.tick(NOW).await.unwrap().remove(0);
    service.dispatch(&firing.id).await.unwrap();
    service
        .dispatch_failed(&firing.id, NOW, "capacity")
        .await
        .unwrap();
    assert!(service.pending(NOW + 4).await.unwrap().is_empty());
    assert_eq!(service.pending(NOW + 5).await.unwrap().len(), 1);
    service
        .dispatch_failed(&firing.id, NOW + 5, "capacity")
        .await
        .unwrap();
    assert!(service.pending(NOW + 34).await.unwrap().is_empty());
    assert_eq!(service.pending(NOW + 35).await.unwrap().len(), 1);
    let last = service
        .dispatch_failed(&firing.id, NOW + 35, "capacity")
        .await
        .unwrap();
    assert_eq!((last.status, last.attempts), (FiringStatus::Failed, 3));
    assert!(service.dispatch(&firing.id).await.is_err());
    let after = current(&store).await;
    assert_eq!((after.runs, after.remaining_micros), (2, 250));
    assert!(after.enabled);
    assert_eq!(after.last_error.as_deref(), Some("capacity"));
    assert_eq!(store.list().await.unwrap().len(), 1);
}

#[tokio::test]
async fn disabling_stops_new_firings_but_keeps_accepted_work() {
    let (_dir, store, service) = fixture().await;
    schedule(&store, json!({})).await;
    let firing = service.tick(NOW).await.unwrap().remove(0);
    service.set_enabled("nightly", false, NOW).await.unwrap();
    assert!(service.tick(NOW + 6000).await.unwrap().is_empty());
    assert_eq!(service.pending(NOW).await.unwrap()[0].id, firing.id);
    service.set_enabled("nightly", true, NOW).await.unwrap();
    schedule(&store, json!({"remaining_micros":10})).await;
    assert!(service.tick(NOW).await.unwrap().is_empty());
    assert!(!current(&store).await.enabled);
}

fn sign(secret: &str, body: &[u8]) -> String {
    format!(
        "sha256={}",
        wave_core::security::hmac_sha256(secret.as_bytes(), body)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    )
}

#[test]
fn hmac_matches_the_published_vector() {
    let digest = wave_core::security::hmac_sha256(b"Jefe", b"what do ya want for nothing?");
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    assert_eq!(
        hex,
        "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
    );
}

#[tokio::test]
async fn signed_deliveries_are_authenticated_and_deduplicated() {
    let (_dir, store, service) = fixture().await;
    schedule(
        &store,
        json!({"event":{"provider":"github","secret_env":"WAVE_FIXTURE_HOOK","events":["push"]}}),
    )
    .await;
    assert!(service.tick(NOW + 6000).await.unwrap().is_empty());
    let secret = "fictional-webhook-secret";
    let body = br#"{"ref":"main"}"#;
    let signature = sign(secret, body);
    let delivery = |signature: &str, id: &str, body: &[u8]| {
        verify_github(
            GithubDelivery {
                source_id: "nightly",
                delivery_id: id,
                event: "push",
                signature,
                body,
            },
            secret,
        )
    };
    assert!(delivery("sha256=00", "d-1", body).is_err());
    assert!(delivery(&signature, "", body).is_err());
    assert!(delivery(&signature, "d-1", &vec![0; 1_048_577]).is_err());
    let first = service
        .accept(delivery(&signature, "d-1", body).unwrap(), NOW)
        .await
        .unwrap();
    assert_eq!(first.status, DeliveryStatus::Accepted);
    let again = service
        .accept(delivery(&signature, "d-1", body).unwrap(), NOW + 9)
        .await
        .unwrap();
    assert_eq!(again.firing_id, first.firing_id);
    assert_eq!(current(&store).await.runs, 3);
    let other = br#"{"ref":"other"}"#;
    let conflict = service
        .accept(delivery(&sign(secret, other), "d-1", other).unwrap(), NOW)
        .await
        .unwrap_err();
    assert_eq!(conflict.kind(), ErrorKind::Conflict);
    service.set_enabled("nightly", false, NOW).await.unwrap();
    let ignored = service
        .accept(delivery(&signature, "d-2", body).unwrap(), NOW)
        .await
        .unwrap();
    assert_eq!(ignored.status, DeliveryStatus::Rejected);
    assert!(ignored.reason.is_some());
    assert_eq!(service.firings("nightly").await.unwrap().len(), 1);
    assert_eq!(service.deliveries("nightly").await.unwrap().len(), 2);
}
