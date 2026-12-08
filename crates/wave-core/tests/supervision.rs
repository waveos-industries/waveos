#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use std::{
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    },
    time::Duration,
};
use wave_core::{
    ErrorKind,
    clock::Clock,
    config::Config,
    contracts::run_history,
    domain::{State, Task},
    engine::Engine,
    runs::{RunOutcome, RunService},
    store::Store,
    supervision::{LeaseService, RecoveryDecision, RecoveryService, Timing},
    workspace::Lock,
};

struct Manual(AtomicI64);

impl Manual {
    fn at(millis: i64) -> Arc<Self> {
        Arc::new(Self(AtomicI64::new(millis)))
    }

    fn advance(&self, millis: i64) {
        self.0.fetch_add(millis, Ordering::SeqCst);
    }
}

impl Clock for Manual {
    fn wall_millis(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}

async fn fixture(root: &std::path::Path) -> (Store, String) {
    let store = Store::open(root).await.unwrap();
    store
        .insert(&Task::new("TASK-1".into(), "implement".into(), 1000, 1000))
        .await
        .unwrap();
    let run = RunService::new(store.clone())
        .start("TASK-1", "request-1")
        .await
        .unwrap();
    (store, run.id)
}

#[tokio::test]
async fn claim_race_has_one_owner_and_expired_generations_are_fenced() {
    let dir = tempfile::tempdir().unwrap();
    let (store, run) = fixture(dir.path()).await;
    let clock = Manual::at(1_000_000);
    let leases = LeaseService::new(store.clone(), clock.clone(), Timing::default());
    let other = LeaseService::new(
        Store::open(dir.path()).await.unwrap(),
        clock.clone(),
        Timing::default(),
    );
    let (first, second) = tokio::join!(leases.claim(&run, "one"), other.claim(&run, "two"));
    let (winner, loser) = match (first, second) {
        (Ok(grant), Err(error)) | (Err(error), Ok(grant)) => (grant, error),
        results => panic!("expected one owner: {}", results.0.is_ok()),
    };
    assert_eq!(loser.kind(), ErrorKind::Conflict);
    assert_eq!(winner.proof.generation, 1);
    store.reserve("TASK-1", 10, 10).await.unwrap();
    clock.advance(30_000);
    leases.renew(&winner.proof).await.unwrap();
    clock.advance(61_000);
    assert_eq!(
        leases.renew(&winner.proof).await.unwrap_err().kind(),
        ErrorKind::Conflict
    );
    let next = leases.claim(&run, "three").await.unwrap();
    assert_eq!(next.proof.generation, 2);
    let stale = leases.fenced(&winner.proof);
    for rejected in [
        stale.settle("TASK-1", 5, 5).await,
        stale.settle_reserved("TASK-1").await,
        stale
            .transition("TASK-1", State::Slicing, None)
            .await
            .map(drop),
        stale.record("TASK-1", "agent_chunk", &"late").await,
        RunService::new(stale.clone())
            .finish(&run, RunOutcome::Done)
            .await,
    ] {
        assert_eq!(rejected.unwrap_err().kind(), ErrorKind::Conflict);
    }
    assert!(store.events("TASK-1").await.unwrap().is_empty());
    assert_eq!(store.get("TASK-1").await.unwrap().spent_micros, 0);
    let current = leases.fenced(&next.proof);
    current.settle("TASK-1", 5, 5).await.unwrap();
    RunService::new(current)
        .finish(&run, RunOutcome::Done)
        .await
        .unwrap();
}

#[tokio::test]
async fn backward_clock_jump_holds_reclaim() {
    let dir = tempfile::tempdir().unwrap();
    let (store, run) = fixture(dir.path()).await;
    let clock = Manual::at(1_000_000);
    let leases = LeaseService::new(store.clone(), clock.clone(), Timing::default());
    leases.claim(&run, "one").await.unwrap();
    clock.advance(-500_000);
    assert_eq!(
        leases.claim(&run, "two").await.unwrap_err().kind(),
        ErrorKind::Conflict
    );
    let recovery = RecoveryService::new(dir.path().to_owned(), store.clone(), clock.clone());
    assert!(matches!(
        recovery.reconcile(&run).await.unwrap(),
        RecoveryDecision::Held { .. }
    ));
    assert_eq!(
        RunService::new(store).get(&run).await.unwrap().outcome,
        None
    );
}

#[tokio::test]
async fn recovery_waits_for_the_worker_and_is_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let (store, run) = fixture(dir.path()).await;
    store
        .transition("TASK-1", State::Slicing, None)
        .await
        .unwrap();
    let clock = Manual::at(1_000_000);
    let leases = LeaseService::new(store.clone(), clock.clone(), Timing::default());
    let grant = leases.claim(&run, "hung").await.unwrap();
    let recovery = RecoveryService::new(dir.path().to_owned(), store.clone(), clock.clone());
    let worker = Lock::acquire(&dir.path().join(".waveos/locks/task-TASK-1.lock")).unwrap();
    clock.advance(120_000);
    assert!(matches!(
        recovery.reconcile(&run).await.unwrap(),
        RecoveryDecision::Held { .. }
    ));
    assert_eq!(store.get("TASK-1").await.unwrap().state, State::Slicing);
    assert!(
        leases
            .fenced(&grant.proof)
            .record("TASK-1", "agent_chunk", &"late")
            .await
            .is_err()
    );
    drop(worker);
    assert_eq!(
        recovery.reconcile(&run).await.unwrap(),
        RecoveryDecision::Reconciled
    );
    assert_eq!(
        recovery.reconcile(&run).await.unwrap(),
        RecoveryDecision::NotNeeded
    );
    assert_eq!(store.get("TASK-1").await.unwrap().state, State::NeedsYou);
}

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
async fn quiet_provider_keeps_ownership_and_only_warns() {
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
 elif m=='session/prompt':
  open('result.txt','w').write('done');time.sleep(2);v={'stopReason':'end_turn'}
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
    let mut task = Task::new("TASK-1".into(), "implement".into(), 1000, 1000);
    task.verify = vec!["true".into()];
    store.insert(&task).await.unwrap();
    let engine = Engine::new(dir.path().to_owned(), config, store.clone()).with_timing(Timing {
        renew: Duration::from_millis(100),
        lease: Duration::from_millis(700),
        silence: Duration::from_millis(400),
    });
    engine.run("TASK-1").await.unwrap();
    assert_eq!(store.get("TASK-1").await.unwrap().state, State::Done);
    let history = run_history(&store, "TASK-1").await.unwrap();
    let summary = &history.runs[0];
    assert_eq!(summary.run.outcome, Some(RunOutcome::Done));
    let health = summary.health.as_ref().unwrap();
    assert!(health.warning.as_deref().unwrap().contains("silent"));
    assert!(summary.lease.is_none());
}
