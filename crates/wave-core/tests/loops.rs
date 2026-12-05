#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use std::{path::Path, process::Command};
use wave_core::{
    ErrorKind,
    agents::{AgentDefinition, AgentService},
    budget::{BudgetService, UsageLimit},
    config::Config,
    domain::{State, Task},
    loops::{
        LoopDefinition, LoopOutcome, LoopService, LoopStatus, ReviewAction, ReviewDecision,
        StepKind, StepStatus,
    },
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
    std::fs::write(dir.path().join(".gitignore"), ".waveos/\n").unwrap();
    dir
}

fn config(fixture: &Path, action: &str) -> Config {
    let script = fixture.join("agent.py");
    std::fs::write(
        &script,
        format!(
            "import sys,json,pathlib
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if m=='initialize':v={{'protocolVersion':1}}
 elif m=='session/new':v={{'sessionId':'s1'}}
 elif m=='session/prompt':
  {action}
  v={{'stopReason':'end_turn'}}
 else:v={{}}
 if 'id' in r:print(json.dumps({{'jsonrpc':'2.0','id':r['id'],'result':v}}),flush=True)
"
        ),
    )
    .unwrap();
    let mut config = Config::default();
    config.policy.strict_budget = false;
    config.policy.max_attempts = 1;
    config.models.deep.command = vec!["python3".into(), script.to_string_lossy().into_owned()];
    config
}

fn definition(verify: &[&str]) -> LoopDefinition {
    LoopDefinition::new(
        "ship",
        "Ship it",
        "create result.txt",
        verify.iter().map(|part| (*part).to_owned()).collect(),
        1000,
        1000,
    )
}

async fn service(root: &Path, config: Config) -> (Store, LoopService) {
    let store = Store::open(root).await.unwrap();
    let loops = LoopService::new(root.to_owned(), config, store.clone());
    (store, loops)
}

const WRITE: &str = "pathlib.Path('result.txt').write_text('done')";

#[tokio::test]
async fn invalid_definitions_never_dispatch() {
    let dir = repo();
    let (store, loops) = service(dir.path(), Config::default()).await;
    let mut cases = Vec::new();
    for iterations in [0, 21] {
        let mut case = definition(&["true"]);
        case.max_iterations = iterations;
        cases.push(case);
    }
    let mut free = definition(&["true"]);
    free.cost_ceiling_micros = 0;
    cases.push(free);
    cases.push(definition(&[]));
    let mut ghost = definition(&["true"]);
    ghost.agent = Some("ghost".into());
    cases.push(ghost);
    let mut unreviewed = definition(&["true"]);
    unreviewed.human_approval = false;
    cases.push(unreviewed);
    for case in cases {
        let error = loops.publish(case).await.unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Invalid, "{error}");
    }
    assert!(serde_json::from_value::<LoopDefinition>(serde_json::json!({"id":"x","name":"x","prompt":"x","verify":["true"],"cost_ceiling_micros":1,"token_budget":1,"steps":[{"kind":"deploy"}]})).is_err());
    assert!(store.list().await.unwrap().is_empty());
}

#[tokio::test]
async fn children_share_one_ceiling_and_settle_once() {
    let dir = repo();
    let (store, _) = service(dir.path(), Config::default()).await;
    let budgets = BudgetService::new(store.clone());
    let account = budgets
        .open(UsageLimit {
            cost_micros: 100,
            tokens: 100,
        })
        .await
        .unwrap();
    let half = UsageLimit {
        cost_micros: 60,
        tokens: 60,
    };
    let other = BudgetService::new(Store::open(dir.path()).await.unwrap());
    let (first, second) = tokio::join!(
        budgets.reserve(&account, "RUN-a", half),
        other.reserve(&account, "RUN-b", half)
    );
    assert_eq!(usize::from(first.is_ok()) + usize::from(second.is_ok()), 1);
    let reservation = first.or(second).unwrap();
    let actual = UsageLimit {
        cost_micros: 30,
        tokens: 30,
    };
    budgets.settle(&reservation.id, actual).await.unwrap();
    assert!(budgets.settle(&reservation.id, actual).await.is_err());
    let balance = budgets.balance(&account).await.unwrap();
    assert_eq!(
        (balance.spent.cost_micros, balance.reserved.cost_micros),
        (30, 0)
    );
    assert_eq!(balance.available.cost_micros, 70);
    for id in ["TASK-1", "TASK-2"] {
        store
            .insert(&Task::new(id.into(), "child".into(), 1000, 1000))
            .await
            .unwrap();
        budgets.link(id, &account).await.unwrap();
    }
    store.reserve("TASK-1", 50, 50).await.unwrap();
    assert!(store.reserve("TASK-2", 50, 50).await.is_err());
    store.settle("TASK-1", 40, 40).await.unwrap();
    assert!(store.reserve("TASK-2", 31, 31).await.is_err());
    store.reserve("TASK-2", 30, 30).await.unwrap();
    store.settle_reserved("TASK-2").await.unwrap();
    assert!(store.reserve("TASK-2", 1, 1).await.is_err());
    assert_eq!(
        budgets.balance(&account).await.unwrap().spent.cost_micros,
        100
    );
}

#[tokio::test]
async fn satisfied_state_is_a_no_op_without_a_model_call() {
    let dir = repo();
    let (store, loops) = service(dir.path(), Config::default()).await;
    loops.publish(definition(&["true"])).await.unwrap();
    let run = loops.start("ship", "request-1").await.unwrap();
    let finished = loops.drive(&run.id).await.unwrap();
    assert_eq!(finished.outcome, Some(LoopOutcome::NoOp));
    assert!(store.list().await.unwrap().is_empty());
    assert_eq!(loops.start("ship", "request-1").await.unwrap().id, run.id);
}

#[tokio::test]
async fn evidence_review_and_restart_lead_to_done_once() {
    let dir = repo();
    let fixture = tempfile::tempdir().unwrap();
    let config = config(fixture.path(), WRITE);
    let (store, loops) = service(dir.path(), config.clone()).await;
    loops
        .publish(definition(&["test", "-f", "result.txt"]))
        .await
        .unwrap();
    let run = loops.start("ship", "request-1").await.unwrap();
    let waiting = loops.drive(&run.id).await.unwrap();
    assert_eq!(waiting.status, LoopStatus::Waiting);
    assert_eq!(waiting.outcome, None);
    store.close().await;
    let (reopened, restarted) = service(dir.path(), config).await;
    let pending = restarted.drive(&run.id).await.unwrap();
    assert_eq!(pending.revision, waiting.revision);
    let approve = ReviewDecision {
        action: ReviewAction::Approve,
        actor: "operator".into(),
        findings: String::new(),
    };
    let done = restarted
        .decide(&run.id, pending.revision, approve.clone())
        .await
        .unwrap();
    assert_eq!(done.outcome, Some(LoopOutcome::Done));
    let duplicate = restarted
        .decide(&run.id, pending.revision, approve)
        .await
        .unwrap_err();
    assert_eq!(duplicate.kind(), ErrorKind::Conflict);
    assert_eq!(reopened.list().await.unwrap().len(), 1);
    let steps = restarted.steps(&run.id).await.unwrap();
    assert_eq!(
        steps.iter().map(|step| step.kind).collect::<Vec<_>>(),
        [StepKind::Implement, StepKind::Verify, StepKind::Review]
    );
    assert!(
        steps
            .iter()
            .all(|step| step.status == StepStatus::Completed)
    );
}

#[tokio::test]
async fn failing_verification_exhausts_at_the_iteration_limit() {
    let dir = repo();
    let fixture = tempfile::tempdir().unwrap();
    let (store, loops) = service(
        dir.path(),
        config(
            fixture.path(),
            "open('notes.txt','a').write('attempt\\\\n')",
        ),
    )
    .await;
    loops.publish(definition(&["false"])).await.unwrap();
    let run = loops.start("ship", "request-1").await.unwrap();
    let finished = loops.drive(&run.id).await.unwrap();
    assert_eq!(finished.outcome, Some(LoopOutcome::Exhausted));
    assert_eq!(finished.iteration, 3);
    assert_eq!(store.list().await.unwrap().len(), 3);
}

#[tokio::test]
async fn unchanged_workspace_and_findings_stall() {
    let dir = repo();
    let fixture = tempfile::tempdir().unwrap();
    let (_, loops) = service(dir.path(), config(fixture.path(), "pass")).await;
    loops.publish(definition(&["false"])).await.unwrap();
    let run = loops.start("ship", "request-1").await.unwrap();
    let finished = loops.drive(&run.id).await.unwrap();
    assert_eq!(finished.outcome, Some(LoopOutcome::Stalled));
    assert_eq!(finished.iteration, 2);
}

#[tokio::test]
async fn repeated_findings_with_a_changed_workspace_do_not_stall() {
    let dir = repo();
    let fixture = tempfile::tempdir().unwrap();
    let (_, loops) = service(
        dir.path(),
        config(fixture.path(), "open('result.txt','a').write('x')"),
    )
    .await;
    loops
        .publish(definition(&["test", "-f", "result.txt"]))
        .await
        .unwrap();
    let run = loops.start("ship", "request-1").await.unwrap();
    let revise = |actor: &str| ReviewDecision {
        action: ReviewAction::Revise,
        actor: actor.into(),
        findings: "same finding".into(),
    };
    let mut current = loops.drive(&run.id).await.unwrap();
    for _ in 0..2 {
        loops
            .decide(&run.id, current.revision, revise("operator"))
            .await
            .unwrap();
        current = loops.drive(&run.id).await.unwrap();
        assert_eq!(current.status, LoopStatus::Waiting, "{:?}", current.outcome);
    }
    let exhausted = loops
        .decide(&run.id, current.revision, revise("operator"))
        .await
        .unwrap();
    assert_eq!(exhausted.outcome, Some(LoopOutcome::Exhausted));
}

#[tokio::test]
async fn infrastructure_failures_stop_after_two_and_cancel_stops_dispatch() {
    let dir = repo();
    let mut broken = Config::default();
    broken.policy.strict_budget = false;
    broken.models.deep.command = vec!["waveos-fixture-missing-agent".into()];
    let (store, loops) = service(dir.path(), broken).await;
    loops.publish(definition(&["false"])).await.unwrap();
    let run = loops.start("ship", "request-1").await.unwrap();
    let failed = loops.drive(&run.id).await.unwrap();
    assert_eq!(failed.outcome, Some(LoopOutcome::Failed));
    assert_eq!(store.list().await.unwrap().len(), 2);
    let second = loops.start("ship", "request-2").await.unwrap();
    loops.cancel(&second.id).await.unwrap();
    let canceled = loops.drive(&second.id).await.unwrap();
    assert_eq!(canceled.outcome, Some(LoopOutcome::Canceled));
    assert_eq!(store.list().await.unwrap().len(), 2);
}

async fn reviewer(store: &Store, fixture: &Path, reply: &str) {
    let script = fixture.join("reviewer.py");
    std::fs::write(
        &script,
        format!(
            "import sys,json
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if m=='initialize':v={{'protocolVersion':1}}
 elif m=='session/new':v={{'sessionId':'r1'}}
 elif m=='session/prompt':
  print(json.dumps({{'jsonrpc':'2.0','method':'session/update','params':{{'sessionId':'r1','update':{{'sessionUpdate':'agent_message_chunk','content':{{'type':'text','text':{reply:?}}}}}}}}}),flush=True)
  v={{'stopReason':'end_turn'}}
 else:v={{}}
 if 'id' in r:print(json.dumps({{'jsonrpc':'2.0','id':r['id'],'result':v}}),flush=True)
"
        ),
    )
    .unwrap();
    let mut model = Config::default().models.deep;
    model.command = vec!["python3".into(), script.to_string_lossy().into_owned()];
    AgentService::new(store.clone())
        .publish("", AgentDefinition::new("judge", "Judge", model), None)
        .await
        .unwrap();
}

#[tokio::test]
async fn reviewer_agent_findings_finish_or_fail_honestly() {
    for (reply, outcome) in [
        (r#"{"approve":true,"findings":[]}"#, LoopOutcome::Done),
        ("looks good to me", LoopOutcome::Failed),
    ] {
        let dir = repo();
        let fixture = tempfile::tempdir().unwrap();
        let (store, loops) = service(dir.path(), config(fixture.path(), WRITE)).await;
        reviewer(&store, fixture.path(), reply).await;
        let mut case = definition(&["test", "-f", "result.txt"]);
        case.reviewer = Some("judge".into());
        case.human_approval = false;
        loops.publish(case).await.unwrap();
        let run = loops.start("ship", "request-1").await.unwrap();
        let finished = loops.drive(&run.id).await.unwrap();
        assert_eq!(finished.outcome, Some(outcome), "{:?}", finished.reason);
    }
}

#[tokio::test]
async fn children_receive_only_the_remaining_parent_budget() {
    let dir = repo();
    let fixture = tempfile::tempdir().unwrap();
    let (store, loops) = service(dir.path(), config(fixture.path(), WRITE)).await;
    loops
        .publish(definition(&["test", "-f", "result.txt"]))
        .await
        .unwrap();
    let run = loops.start("ship", "request-1").await.unwrap();
    let budgets = BudgetService::new(store.clone());
    let spent = UsageLimit {
        cost_micros: 400,
        tokens: 300,
    };
    let earlier = budgets
        .reserve(&run.budget_account_id, "earlier", spent)
        .await
        .unwrap();
    budgets.settle(&earlier.id, spent).await.unwrap();
    loops.drive(&run.id).await.unwrap();
    let child = &store.list().await.unwrap()[0];
    assert_eq!((child.cost_ceiling_micros, child.token_budget), (600, 700));
}

#[tokio::test]
async fn interrupted_step_pauses_for_reconciliation() {
    let dir = repo();
    let fixture = tempfile::tempdir().unwrap();
    let config = config(fixture.path(), "__import__('time').sleep(30)");
    let (store, loops) = service(dir.path(), config.clone()).await;
    loops.publish(definition(&["false"])).await.unwrap();
    let run = loops.start("ship", "request-1").await.unwrap();
    let worker = loops.clone();
    let id = run.id.clone();
    let driving = tokio::spawn(async move { worker.drive(&id).await });
    tokio::time::timeout(std::time::Duration::from_secs(20), async {
        loop {
            if store
                .list()
                .await
                .unwrap()
                .iter()
                .any(|task| task.state == State::InProgress)
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    driving.abort();
    assert!(driving.await.unwrap_err().is_cancelled());
    let paused = loops.drive(&run.id).await.unwrap();
    assert_eq!(paused.status, LoopStatus::Waiting);
    assert!(
        loops
            .steps(&run.id)
            .await
            .unwrap()
            .iter()
            .any(|step| step.status == StepStatus::Uncertain)
    );
    let balance = loops.balance(&run.id).await.unwrap();
    assert_eq!(balance.reserved, UsageLimit::default());
    let child = &store.list().await.unwrap()[0];
    assert_eq!(child.state, State::NeedsYou);
    let approve = ReviewDecision {
        action: ReviewAction::Approve,
        actor: "operator".into(),
        findings: String::new(),
    };
    assert_eq!(
        loops
            .decide(&run.id, paused.revision, approve)
            .await
            .unwrap_err()
            .kind(),
        ErrorKind::Invalid
    );
}

#[tokio::test]
async fn cancel_reaches_the_active_child_and_stops_dispatch() {
    let dir = repo();
    let fixture = tempfile::tempdir().unwrap();
    let config = config(fixture.path(), "__import__('time').sleep(30)");
    let (store, loops) = service(dir.path(), config).await;
    loops.publish(definition(&["false"])).await.unwrap();
    let run = loops.start("ship", "request-1").await.unwrap();
    let worker = loops.clone();
    let id = run.id.clone();
    let driving = tokio::spawn(async move { worker.drive(&id).await });
    let finished = tokio::time::timeout(std::time::Duration::from_secs(20), async {
        loop {
            if store
                .list()
                .await
                .unwrap()
                .iter()
                .any(|task| task.state == State::InProgress)
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        loops.cancel(&run.id).await.unwrap();
        driving.await.unwrap().unwrap()
    })
    .await
    .unwrap();
    assert_eq!(finished.outcome, Some(LoopOutcome::Canceled));
    let tasks = store.list().await.unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].state, State::Canceled);
    assert_eq!(
        loops.balance(&run.id).await.unwrap().reserved,
        UsageLimit::default()
    );
}
