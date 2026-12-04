#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use wave_core::planning::Plan;

fn plan() -> serde_json::Value {
    serde_json::json!({"prd":"Goal and acceptance", "specification":"Global constraints\n<!-- section: core -->\nImplementation", "tasks":[{"id":"TASK-1","title":"first","prompt":"Implement first","sections":["core"],"dependencies":[],"verify":["cargo","test"]},{"id":"TASK-2","title":"second","prompt":"Implement second","sections":["core"],"dependencies":["TASK-1"],"verify":["cargo","test"]}]})
}

#[test]
fn accepts_acyclic_plan_with_referenced_sections() {
    let parsed: Plan = serde_json::from_value(plan()).unwrap();
    assert!(parsed.validate().is_ok());
}

#[test]
fn rejects_dependency_cycles() {
    let mut value = plan();
    value["tasks"][0]["dependencies"] = serde_json::json!(["TASK-2"]);
    let parsed: Plan = serde_json::from_value(value).unwrap();
    assert!(parsed.validate().is_err());
}

#[test]
fn rejects_unknown_context_sections() {
    let mut value = plan();
    value["tasks"][0]["sections"] = serde_json::json!(["missing"]);
    let parsed: Plan = serde_json::from_value(value).unwrap();
    assert!(parsed.validate().is_err());
}

#[tokio::test]
async fn import_is_atomic_on_duplicate_task_ids() {
    let dir = tempfile::tempdir().unwrap();
    let store = wave_core::store::Store::open(dir.path()).await.unwrap();
    store
        .insert(&wave_core::domain::Task::new(
            "TASK-2".into(),
            "existing".into(),
            100,
            100,
        ))
        .await
        .unwrap();
    let parsed: Plan = serde_json::from_value(plan()).unwrap();
    assert!(
        wave_core::planning::import(
            dir.path(),
            &store,
            &wave_core::config::Config::default(),
            &parsed
        )
        .await
        .is_err()
    );
    assert!(store.get("TASK-1").await.is_err());
    assert!(!dir.path().join(".waveos/spec.md").exists());
}
