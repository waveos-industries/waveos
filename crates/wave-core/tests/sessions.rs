#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use std::{path::Path, process::Command};
use wave_core::{
    ErrorKind,
    config::Config,
    domain::{State, Task},
    engine::Engine,
    runs::{RunOutcome, RunService},
    sessions::{ContinuationMode, ResumeMode, SessionService, TurnInput, TurnStatus},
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

fn agent(directory: &Path, load_session: &str, prompt_action: &str) -> Config {
    let script = directory.join("agent.py");
    std::fs::write(
        &script,
        format!(
            "import sys,json,time
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if m=='initialize':v={{'protocolVersion':1,'agentCapabilities':{{'loadSession':{load_session}}}}}
 elif m=='session/new':v={{'sessionId':'provider-1'}}
 elif m=='session/prompt':
  print(json.dumps({{'jsonrpc':'2.0','method':'session/update','params':{{'sessionId':'provider-1','update':{{'sessionUpdate':'agent_message_chunk','content':{{'type':'text','text':'working'}}}}}}}}),flush=True)
  open('result.txt','w').write('done')
  {prompt_action}
  v={{'stopReason':'end_turn'}}
 else:v={{}}
 if 'id' in r:print(json.dumps({{'jsonrpc':'2.0','id':r['id'],'result':v}}),flush=True)
"
        ),
    )
    .unwrap();
    let mut config = Config::default();
    config.policy.strict_budget = false;
    config.policy.require_red = false;
    config.models.deep.command = vec!["python3".into(), script.to_string_lossy().into_owned()];
    config
}

async fn planned(root: &Path, verify: &str) -> Store {
    let store = Store::open(root).await.unwrap();
    let mut task = Task::new("TASK-1".into(), "implement result".into(), 1000, 1000);
    task.verify = vec![verify.into()];
    store.insert(&task).await.unwrap();
    store
}

#[tokio::test]
async fn execution_records_run_snapshot_session_turn_and_associations() {
    let dir = repo();
    let fixture = tempfile::tempdir().unwrap();
    let store = planned(dir.path(), "true").await;
    let engine = Engine::new(
        dir.path().to_owned(),
        agent(fixture.path(), "True", "pass"),
        store.clone(),
    );
    let run = engine
        .run_request("TASK-1", "request-1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(run.outcome, Some(RunOutcome::Done));
    assert!(run.workspace.is_some());
    assert_eq!(run.config_snapshot.unwrap()["model"]["transport"], "acp");
    let sessions = SessionService::new(store.clone());
    let session = sessions.for_run(&run.id).await.unwrap().unwrap();
    assert_eq!(session.provider_session_id.as_deref(), Some("provider-1"));
    assert_eq!(session.resume_mode, ResumeMode::Native);
    let page = sessions.turns(&session.id, None, 10).await.unwrap();
    assert_eq!(page.turns.len(), 1);
    assert_eq!(page.turns[0].status, TurnStatus::Completed);
    let events = store.events("TASK-1").await.unwrap();
    let chunk = events
        .iter()
        .find(|event| event["kind"] == "agent_chunk")
        .unwrap();
    assert_eq!(chunk["run_id"], run.id.as_str());
    assert_eq!(chunk["attempt"], 1);
    assert_eq!(chunk["turn_id"], page.turns[0].id.as_str());
    assert!(
        events
            .iter()
            .filter(|event| event["kind"] == "evidence")
            .all(|event| event["run_id"] == run.id.as_str())
    );
    let replayed = engine
        .run_request("TASK-1", "request-1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(replayed.id, run.id);
    assert_eq!(
        RunService::new(store).list("TASK-1").await.unwrap().len(),
        1
    );
}

#[tokio::test]
async fn retries_stay_in_one_run_and_new_executions_open_new_runs() {
    let dir = repo();
    let fixture = tempfile::tempdir().unwrap();
    let store = planned(dir.path(), "false").await;
    let engine = Engine::new(
        dir.path().to_owned(),
        agent(fixture.path(), "False", "pass"),
        store.clone(),
    );
    engine.run("TASK-1").await.unwrap();
    engine.approve("TASK-1", None, 0, 0).await.unwrap();
    engine.run("TASK-1").await.unwrap();
    let runs = RunService::new(store.clone()).list("TASK-1").await.unwrap();
    assert_eq!(runs.len(), 2);
    assert!(
        runs.iter()
            .all(|run| run.outcome == Some(RunOutcome::Failed))
    );
    let sessions = SessionService::new(store);
    let session = sessions.for_run(&runs[0].id).await.unwrap().unwrap();
    assert_eq!(session.resume_mode, ResumeMode::None);
    let first = sessions.turns(&session.id, None, 2).await.unwrap();
    assert_eq!(
        first.turns.iter().map(|t| t.ordinal).collect::<Vec<_>>(),
        [1, 2]
    );
    let rest = sessions.turns(&session.id, first.next, 2).await.unwrap();
    assert_eq!(
        rest.turns.iter().map(|t| t.ordinal).collect::<Vec<_>>(),
        [3]
    );
    assert_eq!(rest.next, None);
    let unsupported = sessions
        .continuation(&session.id, ContinuationMode::Native)
        .await
        .unwrap_err();
    assert_eq!(unsupported.kind(), ErrorKind::Invalid);
    let replay = sessions
        .continuation(&session.id, ContinuationMode::Replay)
        .await
        .unwrap();
    assert_eq!(replay.provider_session_id, None);
    assert!(replay.transcript.unwrap().contains("implement result"));
}

#[tokio::test]
async fn canceled_prompt_stays_canceled() {
    let dir = repo();
    let fixture = tempfile::tempdir().unwrap();
    let store = planned(dir.path(), "false").await;
    let engine = Engine::new(
        dir.path().to_owned(),
        agent(fixture.path(), "False", "time.sleep(60)"),
        store.clone(),
    );
    let running = tokio::spawn(async move { engine.run("TASK-1").await });
    let sessions = SessionService::new(store.clone());
    let runs = RunService::new(store.clone());
    let mut session = None;
    for _ in 0..500 {
        if let Some(run) = runs.list("TASK-1").await.unwrap().first()
            && let Some(found) = sessions.for_run(&run.id).await.unwrap()
            && !sessions
                .turns(&found.id, None, 1)
                .await
                .unwrap()
                .turns
                .is_empty()
        {
            session = Some(found);
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    store.request_cancel("TASK-1");
    running.await.unwrap().unwrap();
    let session = session.unwrap();
    assert_eq!(
        sessions.turns(&session.id, None, 1).await.unwrap().turns[0].status,
        TurnStatus::Canceled
    );
    assert_eq!(
        runs.get(&session.run_id).await.unwrap().outcome,
        Some(RunOutcome::Canceled)
    );
}

#[tokio::test]
async fn interrupted_turn_becomes_uncertain_and_is_not_replayed() {
    let dir = repo();
    let store = planned(dir.path(), "true").await;
    let runs = RunService::new(store.clone());
    let sessions = SessionService::new(store.clone());
    let run = runs.start("TASK-1", "request-1").await.unwrap();
    store
        .transition("TASK-1", State::Slicing, None)
        .await
        .unwrap();
    let session = sessions.ensure(&run.id).await.unwrap();
    sessions
        .prompt(&session.id, TurnInput::new("edit files"))
        .await
        .unwrap();
    let busy = sessions
        .prompt(&session.id, TurnInput::new("second"))
        .await
        .unwrap_err();
    assert_eq!(busy.kind(), ErrorKind::Conflict);
    store.reserve("TASK-1", 70, 70).await.unwrap();
    let engine = Engine::new(dir.path().to_owned(), Config::default(), store.clone());
    assert_eq!(engine.recover().await.unwrap(), 1);
    assert_eq!(engine.recover().await.unwrap(), 0);
    let turns = sessions.turns(&session.id, None, 10).await.unwrap().turns;
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].status, TurnStatus::Uncertain);
    assert_eq!(
        runs.get(&run.id).await.unwrap().outcome,
        Some(RunOutcome::Uncertain)
    );
    let usage = runs.usage(&run.id).await.unwrap();
    assert_eq!(usage.len(), 1);
    assert_eq!((usage[0].cost_micros, usage[0].tokens), (70, 70));
    assert_eq!(store.get("TASK-1").await.unwrap().spent_micros, 70);
}

#[tokio::test]
async fn legacy_history_stays_readable_without_invented_sessions() {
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
        "INSERT INTO events (task_id, kind, payload) VALUES ('TASK-1', 'approval', '{\"extra_micros\":5}')",
        "PRAGMA user_version = 5",
    ] {
        sqlx::query(migration)
            .execute(&mut connection)
            .await
            .unwrap();
    }
    let mut task = Task::new("TASK-1".into(), "legacy".into(), 100, 100);
    task.spent_micros = 40;
    task.used_tokens = 9;
    task.state = State::NeedsYou;
    sqlx::query("INSERT INTO tasks (id, payload) VALUES ('TASK-1', ?)")
        .bind(serde_json::to_string(&task).unwrap())
        .execute(&mut connection)
        .await
        .unwrap();
    connection.close().await.unwrap();
    let store = Store::open(dir.path()).await.unwrap();
    let migrated = store.get("TASK-1").await.unwrap();
    assert_eq!(
        (migrated.spent_micros, migrated.used_tokens, migrated.state),
        (40, 9, State::NeedsYou)
    );
    let events = store.events("TASK-1").await.unwrap();
    assert_eq!(events[0]["payload"]["extra_micros"], 5);
    assert!(events[0]["run_id"].is_null());
    assert!(
        RunService::new(store)
            .list("TASK-1")
            .await
            .unwrap()
            .is_empty()
    );
}
