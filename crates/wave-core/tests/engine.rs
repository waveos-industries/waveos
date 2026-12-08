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
    let charged = store.get("TASK-1").await.unwrap();
    assert_eq!((charged.used_tokens, charged.spent_micros), (0, 0));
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

async fn running_agent_cancellation(in_process: bool) {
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
    if in_process {
        store.request_cancel("TASK-1");
    } else {
        std::fs::create_dir_all(dir.path().join(".waveos/cancel")).unwrap();
        std::fs::write(dir.path().join(".waveos/cancel/TASK-1"), "cancel").unwrap();
    }
    tokio::time::timeout(std::time::Duration::from_secs(3), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(store.get("TASK-1").await.unwrap().state, State::Canceled);
}

#[tokio::test]
async fn cancellation_of_running_agent_becomes_terminal() {
    running_agent_cancellation(false).await;
}

#[tokio::test]
async fn in_process_cancellation_does_not_depend_on_the_cancel_file() {
    running_agent_cancellation(true).await;
}

#[tokio::test]
async fn configured_credentials_are_redacted_in_evidence_and_agent_events() {
    const FIXTURE: &str = "fictional-waveos-auth-value";
    if std::env::var("WAVE_REDACTION_FIXTURE").is_err() {
        let result = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "configured_credentials_are_redacted_in_evidence_and_agent_events",
                "--nocapture",
            ])
            .env("WAVE_REDACTION_FIXTURE", "1")
            .env("WAVE_FIXTURE_AUTH", FIXTURE)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        return;
    }
    let dir = repo();
    let fixture = tempfile::tempdir().unwrap();
    let script = fixture.path().join("agent.py");
    std::fs::write(&script, r#"import sys,json,os
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if m=='initialize':v={'protocolVersion':1}
 elif m=='session/new':v={'sessionId':'s1'}
 elif m=='session/prompt':
  open('result.txt','w').write('done')
  for update in [{'sessionUpdate':'agent_message_chunk','content':{'type':'text','text':os.environ['WAVE_FIXTURE_AUTH']}},{'sessionUpdate':'tool_call','toolCallId':'t1','title':os.environ['WAVE_FIXTURE_AUTH'],'status':'completed'}]:
   print(json.dumps({'jsonrpc':'2.0','method':'session/update','params':{'sessionId':'s1','update':update}}),flush=True)
  v={'stopReason':'end_turn'}
 else:v={}
 if 'id' in r:print(json.dumps({'jsonrpc':'2.0','id':r['id'],'result':v}),flush=True)
"#).unwrap();
    let mut config = Config::default();
    config.policy.strict_budget = false;
    config.policy.require_red = false;
    config.models.deep.api_key_env = "WAVE_FIXTURE_AUTH".into();
    config.models.deep.command = vec!["python3".into(), script.to_string_lossy().into_owned()];
    let store = Store::open(dir.path()).await.unwrap();
    let mut task = Task::new("TASK-1".into(), "implement result".into(), 1000, 1000);
    task.verify = vec![
        "sh".into(),
        "-c".into(),
        "printf '%s' \"$WAVE_FIXTURE_AUTH\"".into(),
    ];
    store.insert(&task).await.unwrap();
    Engine::new(dir.path().to_owned(), config, store.clone())
        .run("TASK-1")
        .await
        .unwrap();
    assert_eq!(store.get("TASK-1").await.unwrap().state, State::Done);
    let events = store.events("TASK-1").await.unwrap();
    for kind in ["evidence", "agent_chunk", "tool_activity", "agent_summary"] {
        let matching: Vec<_> = events
            .iter()
            .filter(|event| event["kind"] == kind)
            .collect();
        assert!(!matching.is_empty(), "Missing {kind}");
        let serialized = serde_json::to_string(&matching).unwrap();
        assert!(!serialized.contains(FIXTURE), "Credential in {kind}");
        assert!(serialized.contains("[REDACTED]"), "Unredacted {kind}");
    }
}

#[tokio::test]
async fn agent_activity_persistence_failure_stops_execution_for_review() {
    for kind in ["agent_message_chunk", "tool_call", "tool_call_update"] {
        let dir = repo();
        let fixture = tempfile::tempdir().unwrap();
        let script = fixture.path().join("agent.py");
        let source = r#"import sys,json
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if m=='initialize':v={'protocolVersion':1}
 elif m=='session/new':v={'sessionId':'s1'}
 elif m=='session/prompt':
  update={'sessionUpdate':'UPDATE_KIND','content':{'type':'text','text':'working'},'toolCallId':'t1','title':'working','status':'completed'}
  print(json.dumps({'jsonrpc':'2.0','method':'session/update','params':{'sessionId':'s1','update':update}}),flush=True)
  v={'stopReason':'end_turn'}
 else:v={}
 if 'id' in r:print(json.dumps({'jsonrpc':'2.0','id':r['id'],'result':v}),flush=True)
"#;
        std::fs::write(&script, source.replace("UPDATE_KIND", kind)).unwrap();
        let mut config = Config::default();
        config.policy.strict_budget = false;
        config.policy.require_red = false;
        config.models.deep.command = vec!["python3".into(), script.to_string_lossy().into_owned()];
        let store = Store::open(dir.path()).await.unwrap();
        let pool = sqlx::SqlitePool::connect_with(
            sqlx::sqlite::SqliteConnectOptions::new().filename(dir.path().join(".waveos/state.db")),
        )
        .await
        .unwrap();
        sqlx::query("CREATE TRIGGER reject_activity BEFORE INSERT ON events WHEN NEW.kind IN ('agent_chunk','tool_activity') BEGIN SELECT RAISE(FAIL, 'fixture activity persistence failure'); END")
            .execute(&pool).await.unwrap();
        let mut task = Task::new("TASK-1".into(), "implement result".into(), 1000, 1000);
        task.verify = vec!["true".into()];
        store.insert(&task).await.unwrap();
        Engine::new(dir.path().to_owned(), config, store.clone())
            .run("TASK-1")
            .await
            .unwrap();
        let task = store.get("TASK-1").await.unwrap();
        assert_eq!(task.state, State::NeedsYou, "Failed activity: {kind}");
        assert!(
            task.reason
                .unwrap()
                .contains("fixture activity persistence failure")
        );
        assert!(
            !store
                .events("TASK-1")
                .await
                .unwrap()
                .iter()
                .any(|event| event["kind"] == "evidence")
        );
        pool.close().await;
    }
}

#[tokio::test]
async fn streamed_agent_chunks_are_coalesced_without_losing_text() {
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
 elif m=='session/prompt':
  open('result.txt','w').write('done')
  for n in range(600):
   print(json.dumps({'jsonrpc':'2.0','method':'session/update','params':{'sessionId':'s1','update':{'sessionUpdate':'agent_message_chunk','content':{'type':'text','text':'chunk-%04d;' % n}}}}),flush=True)
   if n == 300:
    print(json.dumps({'jsonrpc':'2.0','method':'session/update','params':{'sessionId':'s1','update':{'sessionUpdate':'tool_call','toolCallId':'t1','title':'midpoint','status':'completed'}}}),flush=True)
  v={'stopReason':'end_turn'}
 else:v={}
 if 'id' in r:print(json.dumps({'jsonrpc':'2.0','id':r['id'],'result':v}),flush=True)
"#,
    )
    .unwrap();
    let mut config = Config::default();
    config.policy.strict_budget = false;
    config.policy.require_red = false;
    config.models.deep.command = vec!["python3".into(), script.to_string_lossy().into_owned()];
    let store = Store::open(dir.path()).await.unwrap();
    let mut task = Task::new("TASK-1".into(), "implement result".into(), 1000, 1000);
    task.verify = vec!["true".into()];
    store.insert(&task).await.unwrap();
    Engine::new(dir.path().to_owned(), config, store.clone())
        .run("TASK-1")
        .await
        .unwrap();
    assert_eq!(store.get("TASK-1").await.unwrap().state, State::Done);
    let events = store.events("TASK-1").await.unwrap();
    let activity: Vec<_> = events
        .iter()
        .filter(|event| event["kind"] == "agent_chunk" || event["kind"] == "tool_activity")
        .collect();
    let chunks: Vec<&str> = activity
        .iter()
        .filter(|event| event["kind"] == "agent_chunk")
        .map(|event| event["payload"].as_str().unwrap())
        .collect();
    let expected: String = (0..600).map(|n| format!("chunk-{n:04};")).collect();
    assert_eq!(chunks.concat(), expected);
    assert!(chunks.len() < 600 / 10, "{} chunk events", chunks.len());
    assert!(chunks.iter().all(|chunk| chunk.len() <= 4096));
    let tool = activity
        .iter()
        .position(|event| event["kind"] == "tool_activity")
        .unwrap();
    let before: String = activity[..tool]
        .iter()
        .map(|event| event["payload"].as_str().unwrap())
        .collect();
    assert_eq!(
        before,
        (0..=300)
            .map(|n| format!("chunk-{n:04};"))
            .collect::<String>()
    );
}

const USAGE_AGENT: &str = r#"import sys,json,time
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if m=='initialize':v={'protocolVersion':1}
 elif m=='session/new':v={'sessionId':'s1'}
 elif m=='session/prompt':
  open('result.txt','w').write(str(time.time_ns()))
  v={'stopReason':'end_turn','usage':{'inputTokens':100,'outputTokens':50}}
 else:v={}
 if 'id' in r:print(json.dumps({'jsonrpc':'2.0','id':r['id'],'result':v}),flush=True)
"#;

fn usage_config(script: &std::path::Path) -> Config {
    let mut config = Config::default();
    config.policy.strict_budget = false;
    config.policy.require_red = false;
    config.models.deep.command = vec!["python3".into(), script.to_string_lossy().into_owned()];
    config.models.deep.input_micros_per_million = 1_000_000;
    config.models.deep.output_micros_per_million = 2_000_000;
    config
}

#[tokio::test]
async fn reported_acp_usage_is_charged_to_the_task() {
    let dir = repo();
    let fixture = tempfile::tempdir().unwrap();
    let script = fixture.path().join("agent.py");
    std::fs::write(&script, USAGE_AGENT).unwrap();
    let store = Store::open(dir.path()).await.unwrap();
    let mut task = Task::new("TASK-1".into(), "implement result".into(), 1000, 1000);
    task.verify = vec!["true".into()];
    store.insert(&task).await.unwrap();
    Engine::new(dir.path().to_owned(), usage_config(&script), store.clone())
        .run("TASK-1")
        .await
        .unwrap();
    let task = store.get("TASK-1").await.unwrap();
    assert_eq!(task.state, State::Done);
    assert_eq!(task.used_tokens, 150);
    assert_eq!(task.spent_micros, 200);
    let events = store.events("TASK-1").await.unwrap();
    let session = events
        .iter()
        .find(|event| event["kind"] == "acp_session")
        .unwrap();
    assert_eq!(session["payload"]["accounting"], "reported");
}

#[tokio::test]
async fn exhausted_token_budget_stops_acp_retries() {
    let dir = repo();
    let fixture = tempfile::tempdir().unwrap();
    let script = fixture.path().join("agent.py");
    std::fs::write(&script, USAGE_AGENT).unwrap();
    let store = Store::open(dir.path()).await.unwrap();
    let mut task = Task::new("TASK-1".into(), "implement result".into(), 1000, 120);
    task.verify = vec!["false".into()];
    store.insert(&task).await.unwrap();
    let engine = Engine::new(dir.path().to_owned(), usage_config(&script), store.clone());
    let outcome = engine.run("TASK-1").await;
    let task = store.get("TASK-1").await.unwrap();
    assert_eq!(task.used_tokens, 150);
    assert_ne!(task.state, State::Done);
    assert!(
        outcome.is_err() || task.state == State::NeedsYou,
        "{outcome:?}"
    );
}

fn resume_agent(
    dir: &std::path::Path,
    log: &std::path::Path,
    load_fails: bool,
) -> std::path::PathBuf {
    let script = dir.join("resume.py");
    std::fs::write(
        &script,
        format!(
            r#"import sys,json,pathlib
log=pathlib.Path({log:?})
def note(text):
 with log.open('a') as f:f.write(text+'\n')
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if m=='initialize':v={{'protocolVersion':1,'agentCapabilities':{{'loadSession':True}}}}
 elif m=='session/new':
  note('new');v={{'sessionId':'s1'}}
 elif m=='session/load':
  note('load:'+r['params']['sessionId'])
  if {fails}:
   print(json.dumps({{'jsonrpc':'2.0','id':r['id'],'error':{{'code':-32603,'message':'unknown session'}}}}),flush=True)
   continue
  v={{}}
 elif m=='session/prompt':
  text=r['params']['prompt'][0]['text']
  note('prompt:'+('short' if 'Verification failed on the previous attempt' in text else 'full'))
  if pathlib.Path('attempt-marker').exists():pathlib.Path('ok.txt').write_text('fixed')
  pathlib.Path('attempt-marker').write_text('1')
  v={{'stopReason':'end_turn'}}
 else:v={{}}
 if 'id' in r:print(json.dumps({{'jsonrpc':'2.0','id':r['id'],'result':v}}),flush=True)
"#,
            fails = if load_fails { "True" } else { "False" },
        ),
    )
    .unwrap();
    script
}

async fn run_resume_scenario(
    load_fails: bool,
    native_resume: bool,
) -> (Vec<String>, Vec<serde_json::Value>, State) {
    let dir = repo();
    let fixture = tempfile::tempdir().unwrap();
    let log = fixture.path().join("log.txt");
    let script = resume_agent(fixture.path(), &log, load_fails);
    let mut config = Config::default();
    config.policy.strict_budget = false;
    config.policy.require_red = false;
    config.policy.native_resume = native_resume;
    config.models.deep.command = vec!["python3".into(), script.to_string_lossy().into_owned()];
    let store = Store::open(dir.path()).await.unwrap();
    let mut task = Task::new("TASK-1".into(), "implement result".into(), 1000, 100_000);
    task.verify = vec!["test".into(), "-f".into(), "ok.txt".into()];
    store.insert(&task).await.unwrap();
    Engine::new(dir.path().to_owned(), config, store.clone())
        .run("TASK-1")
        .await
        .unwrap();
    let lines = std::fs::read_to_string(&log)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    let events = store.events("TASK-1").await.unwrap();
    (lines, events, store.get("TASK-1").await.unwrap().state)
}

#[tokio::test]
async fn failed_verification_retries_resume_the_native_session_with_only_the_feedback() {
    let (log, events, state) = run_resume_scenario(false, true).await;
    assert_eq!(state, State::Done);
    assert_eq!(log, ["new", "prompt:full", "load:s1", "prompt:short"]);
    let sessions: Vec<_> = events
        .iter()
        .filter(|event| event["kind"] == "acp_session")
        .map(|event| event["payload"]["resumed"].clone())
        .collect();
    assert_eq!(sessions, [false, true]);
}

#[tokio::test]
async fn a_failed_native_load_falls_back_to_a_fresh_session_with_the_full_context() {
    let (log, events, state) = run_resume_scenario(true, true).await;
    assert_eq!(state, State::Done);
    assert_eq!(log, ["new", "prompt:full", "load:s1", "new", "prompt:full"]);
    assert!(
        events
            .iter()
            .any(|event| event["kind"] == "acp_resume_fallback")
    );
}

#[tokio::test]
async fn native_resume_can_be_disabled_by_policy() {
    let (log, _, state) = run_resume_scenario(false, false).await;
    assert_eq!(state, State::Done);
    assert_eq!(log, ["new", "prompt:full", "new", "prompt:full"]);
}

#[tokio::test]
async fn context_near_capacity_is_recorded_and_reminded_once() {
    let dir = repo();
    let fixture = tempfile::tempdir().unwrap();
    let log = fixture.path().join("log.txt");
    let script = fixture.path().join("agent.py");
    std::fs::write(
        &script,
        format!(
            r#"import sys,json,pathlib
log=pathlib.Path({log:?})
n=0
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if m=='initialize':v={{'protocolVersion':1}}
 elif m=='session/new':v={{'sessionId':'s1'}}
 elif m=='session/prompt':
  text=r['params']['prompt'][0]['text']
  n=len(log.read_text().splitlines()) if log.exists() else 0
  with log.open('a') as f:f.write(('reminder' if 'nearing capacity' in text else 'plain')+'\n')
  if n==1:pathlib.Path('ok.txt').write_text('fixed')
  print(json.dumps({{'jsonrpc':'2.0','method':'session/update','params':{{'sessionId':'s1','update':{{'sessionUpdate':'usage_update','used':900,'size':1000}}}}}}),flush=True)
  v={{'stopReason':'end_turn'}}
 else:v={{}}
 if 'id' in r:print(json.dumps({{'jsonrpc':'2.0','id':r['id'],'result':v}}),flush=True)
"#
        ),
    )
    .unwrap();
    let mut config = Config::default();
    config.policy.strict_budget = false;
    config.policy.require_red = false;
    config.models.deep.command = vec!["python3".into(), script.to_string_lossy().into_owned()];
    let store = Store::open(dir.path()).await.unwrap();
    let mut task = Task::new("TASK-1".into(), "implement result".into(), 1000, 100_000);
    task.verify = vec!["test".into(), "-f".into(), "ok.txt".into()];
    store.insert(&task).await.unwrap();
    Engine::new(dir.path().to_owned(), config, store.clone())
        .run("TASK-1")
        .await
        .unwrap();
    let lines: Vec<String> = std::fs::read_to_string(&log)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(lines, ["plain", "reminder"]);
    let events = store.events("TASK-1").await.unwrap();
    let usage: Vec<_> = events
        .iter()
        .filter(|event| event["kind"] == "context_usage")
        .collect();
    assert_eq!(usage.len(), 2);
    assert_eq!(usage[0]["payload"]["percent"], 90);
    assert_eq!(usage[0]["payload"]["reminded"], true);
    assert!(
        events
            .iter()
            .any(|event| event["kind"] == "context_signature")
    );
}

#[tokio::test]
async fn a_follow_up_after_completion_resumes_the_native_session_with_only_the_message() {
    let dir = repo();
    let fixture = tempfile::tempdir().unwrap();
    let log = fixture.path().join("log.txt");
    let script = fixture.path().join("agent.py");
    std::fs::write(
        &script,
        format!(
            r#"import sys,json,pathlib,time
log=pathlib.Path({log:?})
def note(text):
 with log.open('a') as f:f.write(text+'\n')
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if m=='initialize':v={{'protocolVersion':1,'agentCapabilities':{{'loadSession':True}}}}
 elif m=='session/new':
  note('new');v={{'sessionId':'s1'}}
 elif m=='session/load':
  note('load:'+r['params']['sessionId']);v={{}}
 elif m=='session/prompt':
  text=r['params']['prompt'][0]['text']
  note('prompt:'+('followup' if text.startswith('Follow-up from the user') else 'full'))
  pathlib.Path('result.txt').write_text(str(time.time_ns()))
  v={{'stopReason':'end_turn'}}
 else:v={{}}
 if 'id' in r:print(json.dumps({{'jsonrpc':'2.0','id':r['id'],'result':v}}),flush=True)
"#
        ),
    )
    .unwrap();
    let mut config = Config::default();
    config.policy.strict_budget = false;
    config.policy.require_red = false;
    config.models.deep.command = vec!["python3".into(), script.to_string_lossy().into_owned()];
    let store = Store::open(dir.path()).await.unwrap();
    let mut task = Task::new("TASK-1".into(), "implement result".into(), 1000, 100_000);
    task.verify = vec!["true".into()];
    store.insert(&task).await.unwrap();
    let engine = Engine::new(dir.path().to_owned(), config, store.clone());
    engine.run("TASK-1").await.unwrap();
    let mut task = store.get("TASK-1").await.unwrap();
    assert_eq!(task.state, State::Done);
    task.prompt.push_str("\n\n---\nFollow-up:\nadd tests");
    task.follow_up = Some("add tests".into());
    task.state = State::Planned;
    store.save(&task).await.unwrap();
    engine.run("TASK-1").await.unwrap();
    let lines: Vec<String> = std::fs::read_to_string(&log)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(lines, ["new", "prompt:full", "load:s1", "prompt:followup"]);
    let task = store.get("TASK-1").await.unwrap();
    assert_eq!(task.state, State::Done);
    assert!(task.follow_up.is_none());
}

async fn run_fork_scenario(
    fork_capable: bool,
) -> (Vec<String>, wave_core::domain::Task, Vec<serde_json::Value>) {
    let dir = repo();
    let fixture = tempfile::tempdir().unwrap();
    let log = fixture.path().join("log.txt");
    let script = fixture.path().join("agent.py");
    std::fs::write(
        &script,
        format!(
            r#"import sys,json,pathlib,time
log=pathlib.Path({log:?})
def note(text):
 with log.open('a') as f:f.write(text+'\n')
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if m=='initialize':v={{'protocolVersion':1,'agentCapabilities':{{'loadSession':True,'sessionCapabilities':{caps}}}}}
 elif m=='session/new':
  note('new');v={{'sessionId':'s1'}}
 elif m=='session/fork':
  note('fork:'+r['params']['sessionId']);v={{'sessionId':'s2'}}
 elif m=='session/prompt':
  text=r['params']['prompt'][0]['text']
  kind='followup' if text.startswith('Follow-up from the user') else ('replay' if 'Conversation so far' in text else 'full')
  note('prompt:'+kind)
  pathlib.Path('result.txt').write_text(str(time.time_ns()))
  v={{'stopReason':'end_turn'}}
 else:v={{}}
 if 'id' in r:print(json.dumps({{'jsonrpc':'2.0','id':r['id'],'result':v}}),flush=True)
"#,
            caps = if fork_capable { "{'fork':{}}" } else { "{}" },
        ),
    )
    .unwrap();
    let mut config = Config::default();
    config.policy.strict_budget = false;
    config.policy.require_red = false;
    config.models.deep.command = vec!["python3".into(), script.to_string_lossy().into_owned()];
    let store = Store::open(dir.path()).await.unwrap();
    let mut task = Task::new("TASK-1".into(), "implement result".into(), 1000, 100_000);
    task.verify = vec!["true".into()];
    store.insert(&task).await.unwrap();
    let engine = Engine::new(dir.path().to_owned(), config, store.clone());
    engine.run("TASK-1").await.unwrap();
    let parent = store.get("TASK-1").await.unwrap();
    let forked = wave_core::fork::create(
        &store,
        &parent,
        "TASK-2".into(),
        Some("try another way".into()),
        None,
    )
    .await
    .unwrap();
    assert_eq!(forked.forked_from.as_deref(), Some("TASK-1"));
    engine.run("TASK-2").await.unwrap();
    let lines = std::fs::read_to_string(&log)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    let events = store.events("TASK-2").await.unwrap();
    (lines, store.get("TASK-2").await.unwrap(), events)
}

#[tokio::test]
async fn a_forked_task_forks_the_native_session_and_sends_only_the_instruction() {
    let (log, task, _) = run_fork_scenario(true).await;
    assert_eq!(log, ["new", "prompt:full", "fork:s1", "prompt:followup"]);
    assert_eq!(task.state, State::Done);
}

#[tokio::test]
async fn a_forked_task_without_native_fork_replays_the_conversation() {
    let (log, task, events) = run_fork_scenario(false).await;
    assert_eq!(log, ["new", "prompt:full", "new", "prompt:replay"]);
    assert_eq!(task.state, State::Done);
    assert!(
        events
            .iter()
            .any(|event| event["kind"] == "acp_fork_fallback")
    );
}

#[tokio::test]
async fn rewinding_drops_later_messages_and_the_native_session() {
    let dir = repo();
    let fixture = tempfile::tempdir().unwrap();
    let log = fixture.path().join("log.txt");
    let script = fixture.path().join("agent.py");
    std::fs::write(
        &script,
        format!(
            r#"import sys,json,pathlib,time
log=pathlib.Path({log:?})
def note(text):
 with log.open('a') as f:f.write(text+'\n')
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if m=='initialize':v={{'protocolVersion':1,'agentCapabilities':{{'loadSession':True}}}}
 elif m=='session/new':
  note('new');v={{'sessionId':'s1'}}
 elif m=='session/load':
  note('load');v={{}}
 elif m=='session/prompt':
  text=r['params']['prompt'][0]['text']
  note('prompt:'+('followup' if text.startswith('Follow-up from the user') else 'full'))
  pathlib.Path('result.txt').write_text(str(time.time_ns()))
  v={{'stopReason':'end_turn'}}
 else:v={{}}
 if 'id' in r:print(json.dumps({{'jsonrpc':'2.0','id':r['id'],'result':v}}),flush=True)
"#
        ),
    )
    .unwrap();
    let mut config = Config::default();
    config.policy.strict_budget = false;
    config.policy.require_red = false;
    config.models.deep.command = vec!["python3".into(), script.to_string_lossy().into_owned()];
    let store = Store::open(dir.path()).await.unwrap();
    let mut task = Task::new("TASK-1".into(), "implement result".into(), 1000, 100_000);
    task.verify = vec!["true".into()];
    store.insert(&task).await.unwrap();
    let engine = Engine::new(dir.path().to_owned(), config, store.clone());
    engine.run("TASK-1").await.unwrap();
    let mut task = store.get("TASK-1").await.unwrap();
    task.prompt.push_str("\n\n---\nFollow-up:\nadd tests");
    task.follow_up = Some("add tests".into());
    task.state = State::Planned;
    store.save(&task).await.unwrap();
    store
        .record("TASK-1", "user_message", &"add tests")
        .await
        .unwrap();
    engine.run("TASK-1").await.unwrap();
    let seq = store
        .events("TASK-1")
        .await
        .unwrap()
        .iter()
        .find(|event| event["kind"] == "user_message")
        .and_then(|event| event["seq"].as_i64())
        .unwrap();
    let rewound = wave_core::rewind::rewind(&store, "TASK-1", seq)
        .await
        .unwrap();
    assert!(!rewound.files_restored);
    let task = store.get("TASK-1").await.unwrap();
    assert_eq!(task.prompt, "implement result");
    assert_eq!(task.state, State::Planned);
    let events = store.events("TASK-1").await.unwrap();
    assert!(events.iter().all(|event| event["kind"] != "user_message"));
    assert!(events.iter().any(|event| event["kind"] == "rewind"));
    engine.run("TASK-1").await.unwrap();
    let lines: Vec<String> = std::fs::read_to_string(&log)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(
        lines,
        [
            "new",
            "prompt:full",
            "load",
            "prompt:followup",
            "new",
            "prompt:full"
        ]
    );
    assert!(
        wave_core::rewind::rewind(&store, "TASK-1", seq)
            .await
            .is_err()
    );
}
