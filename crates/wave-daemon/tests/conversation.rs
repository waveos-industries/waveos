#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use tower::ServiceExt;
use wave_core::{
    domain::{State, Task},
    store::Store,
};

const SESSION: &str = "fixture-session-0123456789abcdefghijklmnop";
const COOKIE: &str = "waveos_session_4321=fixture-session-0123456789abcdefghijklmnop";

async fn app() -> (tempfile::TempDir, axum::Router, Store) {
    let root = tempfile::tempdir().unwrap();
    std::process::Command::new("git")
        .args(["init", "--quiet"])
        .current_dir(root.path())
        .output()
        .unwrap();
    wave_core::project::init(root.path()).await.unwrap();
    let app = wave_daemon::web::application(root.path().to_owned(), 4321, SESSION.into())
        .await
        .unwrap();
    let store = Store::open(root.path()).await.unwrap();
    (root, app, store)
}

async fn post(
    app: &axum::Router,
    uri: &str,
    body: serde_json::Value,
) -> (StatusCode, serde_json::Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(uri)
                .header("host", "127.0.0.1:4321")
                .header("cookie", COOKIE)
                .header("x-waveos-client", "web")
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 2_000_000).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

async fn task_in(store: &Store, id: &str, state: State) -> Task {
    let mut task = Task::new(id.into(), "fixture".into(), 1000, 1000);
    task.state = state;
    task.verify = vec!["true".into()];
    store.insert(&task).await.unwrap();
    task
}

fn kinds(events: &[serde_json::Value], kind: &str) -> Vec<serde_json::Value> {
    events
        .iter()
        .filter(|event| event["kind"] == kind)
        .cloned()
        .collect()
}

#[tokio::test]
async fn invalid_messages_are_rejected_before_touching_the_task() {
    let (_root, app, store) = app().await;
    task_in(&store, "TASK-A", State::Done).await;
    task_in(&store, "TASK-B", State::Canceled).await;
    let (status, _) = post(
        &app,
        "/api/tasks/TASK-A/message",
        serde_json::json!({"text":"  "}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = post(
        &app,
        "/api/tasks/TASK-A/message",
        serde_json::json!({"text":"hi","mode":"interrupt"}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = post(
        &app,
        "/api/tasks/TASK-B/message",
        serde_json::json!({"text":"hi","run":false}),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(store.get("TASK-A").await.unwrap().state, State::Done);
    assert!(store.get("TASK-A").await.unwrap().follow_up.is_none());
}

#[tokio::test]
async fn a_message_to_an_active_task_without_a_steerable_turn_is_queued() {
    let (_root, app, store) = app().await;
    task_in(&store, "TASK-Q", State::InProgress).await;
    let (status, _) = post(
        &app,
        "/api/tasks/TASK-Q/message",
        serde_json::json!({"text":"later please"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(store.queued_count("TASK-Q").await.unwrap(), 1);
    let events = store.events("TASK-Q").await.unwrap();
    let delivery = kinds(&events, "message_delivery");
    assert_eq!(delivery.len(), 1);
    assert_eq!(delivery[0]["payload"]["mode"], "queue");
    assert_eq!(delivery[0]["payload"]["position"], 1);
    assert!(kinds(&events, "user_message").is_empty());
    assert_eq!(store.get("TASK-Q").await.unwrap().state, State::InProgress);
    assert_eq!(
        store.take_queued_messages("TASK-Q").await.unwrap(),
        ["later please"]
    );
}

#[tokio::test]
async fn failed_follow_up_export_preserves_the_queue_and_task() {
    let (root, app, store) = app().await;
    let original = task_in(&store, "TASK-E", State::Done).await;
    store.enqueue_message("TASK-E", "first").await.unwrap();
    std::fs::remove_dir_all(root.path().join(".waveos/tasks")).unwrap();
    std::fs::write(root.path().join(".waveos/tasks"), "blocked").unwrap();
    let (status, _) = post(
        &app,
        "/api/tasks/TASK-E/message",
        serde_json::json!({"text":"second","run":false}),
    )
    .await;
    assert!(!status.is_success());
    assert_eq!(store.get("TASK-E").await.unwrap().prompt, original.prompt);
    assert_eq!(store.get("TASK-E").await.unwrap().state, State::Done);
    assert_eq!(
        store.take_queued_messages("TASK-E").await.unwrap(),
        ["first"]
    );
    assert!(kinds(&store.events("TASK-E").await.unwrap(), "user_message").is_empty());
}

#[tokio::test]
async fn canceled_tasks_keep_their_queued_messages_when_a_follow_up_is_rejected() {
    let (_root, app, store) = app().await;
    task_in(&store, "TASK-C", State::Canceled).await;
    store.enqueue_message("TASK-C", "first").await.unwrap();
    let (status, _) = post(
        &app,
        "/api/tasks/TASK-C/message",
        serde_json::json!({"text":"second","run":false}),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        store.take_queued_messages("TASK-C").await.unwrap(),
        ["first"]
    );
}

#[tokio::test]
async fn queue_mode_never_steers_even_when_a_turn_is_registered() {
    let (_root, app, store) = app().await;
    task_in(&store, "TASK-M", State::InProgress).await;
    let (_registration, mut receiver) = wave_core::steer::register("TASK-M");
    let (status, _) = post(
        &app,
        "/api/tasks/TASK-M/message",
        serde_json::json!({"text":"wait","mode":"queue"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(receiver.try_recv().is_err());
    assert_eq!(
        store.take_queued_messages("TASK-M").await.unwrap(),
        ["wait"]
    );
}

#[tokio::test]
async fn a_message_to_an_active_task_is_steered_into_the_running_turn() {
    let (_root, app, store) = app().await;
    task_in(&store, "TASK-S", State::InProgress).await;
    let (_registration, mut receiver) = wave_core::steer::register("TASK-S");
    let agent = tokio::spawn(async move {
        let command = receiver.recv().await.unwrap();
        let text = command.text.clone();
        command
            .reply
            .send(wave_core::steer::SteerOutcome::Injected)
            .unwrap();
        text
    });
    let (status, _) = post(
        &app,
        "/api/tasks/TASK-S/message",
        serde_json::json!({"text":"use the other file"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(agent.await.unwrap(), "use the other file");
    assert_eq!(store.queued_count("TASK-S").await.unwrap(), 0);
    let events = store.events("TASK-S").await.unwrap();
    assert_eq!(
        kinds(&events, "user_message")[0]["payload"],
        "use the other file"
    );
    assert_eq!(
        kinds(&events, "message_delivery")[0]["payload"]["mode"],
        "steer"
    );
}

#[tokio::test]
async fn a_message_the_agent_cannot_take_falls_back_to_the_queue() {
    let (_root, app, store) = app().await;
    task_in(&store, "TASK-U", State::InProgress).await;
    let (_registration, mut receiver) = wave_core::steer::register("TASK-U");
    tokio::spawn(async move {
        let command = receiver.recv().await.unwrap();
        command
            .reply
            .send(wave_core::steer::SteerOutcome::Unsupported("no".into()))
            .unwrap();
    });
    let (status, _) = post(
        &app,
        "/api/tasks/TASK-U/message",
        serde_json::json!({"text":"hello"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        store.take_queued_messages("TASK-U").await.unwrap(),
        ["hello"]
    );
    let events = store.events("TASK-U").await.unwrap();
    assert_eq!(
        kinds(&events, "message_delivery")[0]["payload"]["mode"],
        "queue"
    );
}

#[tokio::test]
async fn a_message_to_an_idle_task_becomes_a_follow_up_and_absorbs_the_queue() {
    let (_root, app, store) = app().await;
    task_in(&store, "TASK-F", State::Done).await;
    store.enqueue_message("TASK-F", "first").await.unwrap();
    let (status, task) = post(
        &app,
        "/api/tasks/TASK-F/message",
        serde_json::json!({"text":"second","run":false}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(task["state"], "Planned");
    assert_eq!(task["follow_up"], "first\n\nsecond");
    let stored = store.get("TASK-F").await.unwrap();
    assert_eq!(stored.state, State::Planned);
    assert!(
        stored
            .prompt
            .ends_with("\n\n---\nFollow-up:\nfirst\n\nsecond")
    );
    assert_eq!(store.queued_count("TASK-F").await.unwrap(), 0);
    let events = store.events("TASK-F").await.unwrap();
    assert_eq!(
        kinds(&events, "user_message")[0]["payload"],
        "first\n\nsecond"
    );
}

#[tokio::test]
async fn forking_creates_a_linked_task_with_the_instruction() {
    let (_root, app, store) = app().await;
    let parent = task_in(&store, "TASK-P", State::Done).await;
    let (status, created) = post(
        &app,
        "/api/tasks/TASK-P/fork",
        serde_json::json!({"instruction":"try another way"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let id = created["id"].as_str().unwrap();
    assert_ne!(id, "TASK-P");
    let fork = store.get(id).await.unwrap();
    assert_eq!(fork.forked_from.as_deref(), Some("TASK-P"));
    assert_eq!(fork.follow_up.as_deref(), Some("try another way"));
    assert_eq!(fork.state, State::Planned);
    assert_eq!(fork.verify, parent.verify);
    assert!(fork.prompt.ends_with("Follow-up:\ntry another way"));
    let events = store.events(id).await.unwrap();
    assert_eq!(
        kinds(&events, "user_message")[0]["payload"],
        "try another way"
    );
    assert_eq!(store.get("TASK-P").await.unwrap().state, State::Done);
}

#[tokio::test]
async fn forking_refuses_active_tasks_and_unknown_agents() {
    let (_root, app, store) = app().await;
    task_in(&store, "TASK-R", State::InProgress).await;
    task_in(&store, "TASK-D", State::Done).await;
    let (status, _) = post(&app, "/api/tasks/TASK-R/fork", serde_json::json!({})).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, _) = post(
        &app,
        "/api/tasks/TASK-D/fork",
        serde_json::json!({"agent":"missing-agent"}),
    )
    .await;
    assert!(status.is_client_error(), "{status}");
    assert_eq!(store.list().await.unwrap().len(), 2);
}

#[tokio::test]
async fn rewinding_reverts_the_conversation_and_reports_that_files_are_untouched() {
    let (_root, app, store) = app().await;
    let mut task = task_in(&store, "TASK-W", State::Done).await;
    task.prompt = "base\n\n---\nFollow-up:\none\n\n---\nFollow-up:\ntwo".into();
    store.save(&task).await.unwrap();
    store
        .record("TASK-W", "user_message", &"one")
        .await
        .unwrap();
    store
        .record("TASK-W", "agent_summary", &"ok")
        .await
        .unwrap();
    store
        .record("TASK-W", "user_message", &"two")
        .await
        .unwrap();
    let events = store.events("TASK-W").await.unwrap();
    let second = kinds(&events, "user_message")[1]["seq"].as_i64().unwrap();
    let summary = kinds(&events, "agent_summary")[0]["seq"].as_i64().unwrap();
    let (status, _) = post(
        &app,
        "/api/tasks/TASK-W/rewind",
        serde_json::json!({"seq":summary}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, body) = post(
        &app,
        "/api/tasks/TASK-W/rewind",
        serde_json::json!({"seq":second}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["files_restored"], false);
    assert_eq!(body["remaining_messages"], 1);
    let task = store.get("TASK-W").await.unwrap();
    assert_eq!(task.prompt, "base\n\n---\nFollow-up:\none");
    assert_eq!(task.state, State::Planned);
    let events = store.events("TASK-W").await.unwrap();
    assert_eq!(kinds(&events, "user_message").len(), 1);
    assert_eq!(kinds(&events, "rewind").len(), 1);
}

#[tokio::test]
async fn rewinding_an_active_task_is_refused() {
    let (_root, app, store) = app().await;
    task_in(&store, "TASK-X", State::InProgress).await;
    store
        .record("TASK-X", "user_message", &"one")
        .await
        .unwrap();
    let seq = store.events("TASK-X").await.unwrap()[0]["seq"]
        .as_i64()
        .unwrap();
    let (status, _) = post(
        &app,
        "/api/tasks/TASK-X/rewind",
        serde_json::json!({"seq":seq}),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(store.events("TASK-X").await.unwrap().len(), 1);
}

#[tokio::test]
async fn parking_toggles_and_is_refused_while_running() {
    let (_root, app, store) = app().await;
    task_in(&store, "TASK-L", State::Done).await;
    task_in(&store, "TASK-V", State::InProgress).await;
    let (status, task) = post(
        &app,
        "/api/tasks/TASK-L/park",
        serde_json::json!({"parked":true}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(task["parked"], true);
    assert!(store.get("TASK-L").await.unwrap().parked);
    post(
        &app,
        "/api/tasks/TASK-L/park",
        serde_json::json!({"parked":false}),
    )
    .await;
    assert!(!store.get("TASK-L").await.unwrap().parked);
    let (status, _) = post(
        &app,
        "/api/tasks/TASK-V/park",
        serde_json::json!({"parked":true}),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn a_queued_message_runs_as_a_follow_up_after_the_current_run_finishes() {
    let (root, app, store) = app().await;
    let fixture = tempfile::tempdir().unwrap();
    let log = fixture.path().join("log.txt");
    let script = fixture.path().join("agent.py");
    std::fs::write(
        &script,
        format!(
            r#"import sys,json,pathlib,time
log=pathlib.Path({log:?})
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if m=='initialize':v={{'protocolVersion':1}}
 elif m=='session/new':v={{'sessionId':'s1'}}
 elif m=='session/prompt':
  text=r['params']['prompt'][0]['text']
  with log.open('a') as f:f.write(('queued' if 'Follow-up:\nwhen you finish' in text else 'first')+'\n')
  time.sleep(1.5)
  pathlib.Path('result.txt').write_text(str(time.time_ns()))
  v={{'stopReason':'end_turn'}}
 else:v={{}}
 if 'id' in r:print(json.dumps({{'jsonrpc':'2.0','id':r['id'],'result':v}}),flush=True)
"#
        ),
    )
    .unwrap();
    let mut config = wave_core::config::Config::load(root.path()).unwrap();
    config.policy.strict_budget = false;
    config.policy.require_red = false;
    config.models.deep.command = vec!["python3".into(), script.to_string_lossy().into_owned()];
    config.models.fast.command = config.models.deep.command.clone();
    std::fs::write(
        root.path().join("waveos.toml"),
        toml::to_string(&config).unwrap(),
    )
    .unwrap();
    std::process::Command::new("git")
        .args(["add", "-A"])
        .current_dir(root.path())
        .output()
        .unwrap();
    std::process::Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "--quiet",
            "-m",
            "fixture",
        ])
        .current_dir(root.path())
        .output()
        .unwrap();
    let mut task = Task::new("TASK-N".into(), "implement result".into(), 1000, 100_000);
    task.verify = vec!["test".into(), "-f".into(), "result.txt".into()];
    store.insert(&task).await.unwrap();
    let (status, _) = post(&app, "/api/tasks/TASK-N/run", serde_json::json!({})).await;
    assert_eq!(status, StatusCode::OK);
    let started = std::time::Instant::now();
    while store.queued_count("TASK-N").await.unwrap() == 0 {
        let current = store.get("TASK-N").await.unwrap();
        if current.state.active() {
            let (status, _) = post(
                &app,
                "/api/tasks/TASK-N/message",
                serde_json::json!({"text":"when you finish","mode":"queue"}),
            )
            .await;
            assert_eq!(status, StatusCode::OK);
            break;
        }
        assert!(started.elapsed().as_secs() < 20, "run never became active");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let runs = wave_core::runs::RunService::new(store.clone());
    loop {
        let finished = runs
            .list("TASK-N")
            .await
            .unwrap()
            .iter()
            .filter(|run| run.status == wave_core::runs::RunStatus::Finished)
            .count();
        if finished == 2 {
            break;
        }
        assert!(
            started.elapsed().as_secs() < 40,
            "queued follow-up never ran"
        );
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let lines: Vec<String> = std::fs::read_to_string(&log)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(lines, ["first", "queued"]);
    assert_eq!(store.queued_count("TASK-N").await.unwrap(), 0);
    assert_eq!(store.get("TASK-N").await.unwrap().state, State::Done);
}
