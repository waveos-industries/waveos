#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use std::process::Command;
use wave_core::{
    config::Config,
    domain::{State, Task},
    engine::Engine,
    store::Store,
};

fn repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for args in [
        vec!["init", "--quiet"],
        vec![
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "--allow-empty",
            "-m",
            "initial",
        ],
    ] {
        assert!(
            Command::new("git")
                .args(args)
                .current_dir(dir.path())
                .output()
                .unwrap()
                .status
                .success()
        );
    }
    dir
}

#[tokio::test]
async fn task_runs_acp_and_requires_real_verification() {
    let dir = repo();
    let fixture = tempfile::tempdir().unwrap();
    let script = fixture.path().join("agent.py");
    std::fs::write(
        &script,
        r#"import sys,json,pathlib
for line in sys.stdin:
 r=json.loads(line); m=r.get('method')
 if m=='initialize': v={'protocolVersion':1}
 elif m=='session/new': v={'sessionId':'s1'}
 elif m=='session/prompt':
  pathlib.Path('result.txt').write_text('done'); v={'stopReason':'end_turn'}
 else: v={}
 if 'id' in r: print(json.dumps({'jsonrpc':'2.0','id':r['id'],'result':v}),flush=True)
"#,
    )
    .unwrap();
    let mut config = Config::default();
    config.policy.strict_budget = false;
    config.models.deep.command = vec!["python3".into(), script.to_string_lossy().into_owned()];
    let store = Store::open(dir.path()).await.unwrap();
    let mut task = Task::new("TASK-1".into(), "implement result".into(), 500_000, 15000);
    task.verify = vec!["test".into(), "-f".into(), "result.txt".into()];
    store.insert(&task).await.unwrap();
    let engine = Engine::new(dir.path().to_owned(), config, store.clone());
    engine.run("TASK-1").await.unwrap();
    assert_eq!(store.get("TASK-1").await.unwrap().state, State::Done);
    assert_eq!(
        store
            .events("TASK-1")
            .await
            .unwrap()
            .iter()
            .filter(|e| e["kind"] == "evidence")
            .count(),
        2
    );
}

#[tokio::test]
async fn task_without_verification_needs_user() {
    let dir = repo();
    let store = Store::open(dir.path()).await.unwrap();
    store
        .insert(&Task::new(
            "TASK-1".into(),
            "implement result".into(),
            500_000,
            15000,
        ))
        .await
        .unwrap();
    Engine::new(dir.path().to_owned(), Config::default(), store.clone())
        .run("TASK-1")
        .await
        .unwrap();
    assert_eq!(store.get("TASK-1").await.unwrap().state, State::NeedsYou);
}

#[tokio::test]
async fn recovery_requires_approval_and_settles_unknown_reservation_once() {
    let dir = repo();
    let store = Store::open(dir.path()).await.unwrap();
    store
        .insert(&Task::new("TASK-1".into(), "implement".into(), 1000, 1000))
        .await
        .unwrap();
    store
        .transition("TASK-1", State::Slicing, None)
        .await
        .unwrap();
    store.reserve("TASK-1", 100, 100).await.unwrap();
    let engine = Engine::new(dir.path().to_owned(), Config::default(), store.clone());
    assert_eq!(engine.recover().await.unwrap(), 1);
    assert_eq!(engine.recover().await.unwrap(), 0);
    let task = store.get("TASK-1").await.unwrap();
    assert_eq!(task.state, State::NeedsYou);
    assert_eq!(task.spent_micros, 100);
    engine.approve("TASK-1", None, 50, 100).await.unwrap();
    assert_eq!(store.get("TASK-1").await.unwrap().cost_ceiling_micros, 1050);
}

#[tokio::test]
async fn concurrent_recovery_does_not_interrupt_owned_task() {
    let dir = repo();
    let store = Store::open(dir.path()).await.unwrap();
    store
        .insert(&Task::new("TASK-1".into(), "implement".into(), 1000, 1000))
        .await
        .unwrap();
    store
        .transition("TASK-1", State::Slicing, None)
        .await
        .unwrap();
    let _lock =
        wave_core::workspace::Lock::acquire(&dir.path().join(".waveos/locks/task-TASK-1.lock"))
            .unwrap();
    let engine = Engine::new(dir.path().to_owned(), Config::default(), store.clone());
    assert_eq!(engine.recover().await.unwrap(), 0);
    assert_eq!(store.get("TASK-1").await.unwrap().state, State::Slicing);
}

#[tokio::test]
async fn verification_failure_stops_after_three_attempts() {
    let dir = repo();
    let fixture = tempfile::tempdir().unwrap();
    let script = fixture.path().join("agent.py");
    std::fs::write(
        &script,
        r#"import sys,json
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if m=='initialize':v={'protocolVersion':1}
 elif m=='session/new':v={'sessionId':'s1'}
 elif m=='session/prompt':v={'stopReason':'end_turn'}
 else:v={}
 if 'id' in r:print(json.dumps({'jsonrpc':'2.0','id':r['id'],'result':v}),flush=True)
"#,
    )
    .unwrap();
    let mut config = Config::default();
    config.policy.strict_budget = false;
    config.models.deep.command = vec!["python3".into(), script.to_string_lossy().into_owned()];
    let store = Store::open(dir.path()).await.unwrap();
    let mut task = Task::new("TASK-1".into(), "implement result".into(), 1000, 1000);
    task.verify = vec!["false".into()];
    store.insert(&task).await.unwrap();
    Engine::new(dir.path().to_owned(), config, store.clone())
        .run("TASK-1")
        .await
        .unwrap();
    let task = store.get("TASK-1").await.unwrap();
    assert_eq!(task.attempts, 3);
    assert_eq!(task.state, State::NeedsYou);
}

#[tokio::test]
async fn cancellation_of_running_agent_becomes_terminal() {
    let dir = repo();
    let fixture = tempfile::tempdir().unwrap();
    let script = fixture.path().join("agent.py");
    std::fs::write(
        &script,
        r#"import sys,json,time
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if m=='initialize':v={'protocolVersion':1}
 elif m=='session/new':v={'sessionId':'s1'}
 elif m=='session/prompt':time.sleep(60);v={'stopReason':'end_turn'}
 else:v={}
 if 'id' in r:print(json.dumps({'jsonrpc':'2.0','id':r['id'],'result':v}),flush=True)
"#,
    )
    .unwrap();
    let mut config = Config::default();
    config.policy.strict_budget = false;
    config.models.deep.command = vec!["python3".into(), script.to_string_lossy().into_owned()];
    let store = Store::open(dir.path()).await.unwrap();
    let mut task = Task::new("TASK-1".into(), "implement result".into(), 1000, 1000);
    task.verify = vec!["false".into()];
    store.insert(&task).await.unwrap();
    let engine = Engine::new(dir.path().to_owned(), config, store.clone());
    let running = tokio::spawn(async move { engine.run("TASK-1").await });
    for _ in 0..200 {
        if store.get("TASK-1").await.unwrap().state == State::InProgress {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(store.get("TASK-1").await.unwrap().state, State::InProgress);
    std::fs::create_dir_all(dir.path().join(".waveos/cancel")).unwrap();
    std::fs::write(dir.path().join(".waveos/cancel/TASK-1"), "cancel").unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(3), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(store.get("TASK-1").await.unwrap().state, State::Canceled);
}
