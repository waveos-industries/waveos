#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use std::path::Path;
use wave_core::{
    ErrorKind,
    agents::{AgentDefinition, AgentService},
    config::{Config, Transport},
    delegation::{ChildRequest, DelegationService, cancel_task},
    domain::{State, Task, Tier, WorkspaceMode},
    handoff::{HandoffService, HandoffStatus},
    runs::{RunOutcome, RunService},
    sessions::{SessionService, TurnInput},
    store::Store,
    workspace::Workspace,
};

fn git(root: &Path, args: &[&str]) {
    let status = std::process::Command::new("git")
        .args([
            "-c",
            "user.name=fixture",
            "-c",
            "user.email=fixture@example.test",
        ])
        .args(args)
        .current_dir(root)
        .output()
        .unwrap();
    assert!(
        status.status.success(),
        "{}",
        String::from_utf8_lossy(&status.stderr)
    );
}

async fn fixture() -> (tempfile::TempDir, Store, DelegationService, String) {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "--quiet"]);
    std::fs::write(dir.path().join(".gitignore"), ".waveos/\n").unwrap();
    git(dir.path(), &["add", "."]);
    git(dir.path(), &["commit", "--quiet", "-m", "base"]);
    let store = Store::open(dir.path()).await.unwrap();
    let mut parent = Task::new("PARENT".into(), "parent".into(), 1000, 1000);
    parent.verify = vec!["true".into()];
    store.insert(&parent).await.unwrap();
    let run = RunService::new(store.clone())
        .start("PARENT", "first")
        .await
        .unwrap();
    let service = DelegationService::new(dir.path().to_owned(), store.clone());
    (dir, store, service, run.id)
}

fn request(id: &str, cost: u64) -> ChildRequest {
    ChildRequest {
        request_id: id.into(),
        title: format!("child {id}"),
        prompt: "do the part".into(),
        verify: vec!["true".into()],
        agent: None,
        mode: None,
        cost_micros: cost,
        tokens: 100,
    }
}

async fn finish(store: &Store, task: &str) {
    for state in [
        State::Slicing,
        State::Routing,
        State::InProgress,
        State::Verifying,
        State::Done,
    ] {
        store.transition(task, state, None).await.unwrap();
    }
}

#[tokio::test]
async fn limits_hold_under_race_and_requests_are_idempotent() {
    let (_dir, store, service, run) = fixture().await;
    let (a, b, c, d) = tokio::join!(
        service.spawn(&run, request("a", 100)),
        service.spawn(&run, request("b", 100)),
        service.spawn(&run, request("c", 100)),
        service.spawn(&run, request("d", 100)),
    );
    let results = [a, b, c, d];
    assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 3);
    let child = results.into_iter().find_map(Result::ok).unwrap();
    let again = service
        .spawn(&run, request(&child.request_id, 100))
        .await
        .unwrap();
    assert_eq!(again.task_id, child.task_id);
    assert!(
        service
            .spawn(&run, request(&child.request_id, 101))
            .await
            .is_err()
    );
    assert_eq!(store.list().await.unwrap().len(), 4);

    let child_run = RunService::new(store.clone())
        .start(&child.task_id, "child")
        .await
        .unwrap();
    let nested = service
        .spawn(&child_run.id, request("nested", 1))
        .await
        .unwrap_err();
    assert!(nested.to_string().contains("depth"), "{nested}");
}

#[tokio::test]
async fn children_hold_parent_budget_until_they_finish() {
    let (_dir, store, service, run) = fixture().await;
    let mut branch = request("branch", 100);
    branch.mode = Some(WorkspaceMode::Branch);
    assert!(service.spawn(&run, branch).await.is_err());
    let child = service.spawn(&run, request("a", 700)).await.unwrap();
    assert_eq!(
        store.get(&child.task_id).await.unwrap().mode,
        Some(WorkspaceMode::Worktree)
    );
    assert!(service.spawn(&run, request("b", 301)).await.is_err());
    assert!(store.reserve("PARENT", 301, 1).await.is_err());
    store.reserve("PARENT", 300, 1).await.unwrap();
    store.settle("PARENT", 0, 0).await.unwrap();

    store.reserve(&child.task_id, 200, 10).await.unwrap();
    store.settle(&child.task_id, 200, 10).await.unwrap();
    finish(&store, &child.task_id).await;
    let first = service.join(&run).await.unwrap();
    let restarted = DelegationService::new(_dir.path().to_owned(), store.clone());
    let second = restarted.join(&run).await.unwrap();
    assert_eq!((first.pending, second.pending), (0, 0));
    assert_eq!(second.children[0].spent_micros, 200);
    assert_eq!(second.notifications.len(), 1);
    assert!(store.reserve("PARENT", 801, 1).await.is_err());
    store.reserve("PARENT", 800, 1).await.unwrap();
}

#[tokio::test]
async fn parent_cannot_finish_before_children_are_integrated() {
    let (dir, store, service, run) = fixture().await;
    let child = service.spawn(&run, request("a", 10)).await.unwrap();
    for state in [
        State::Slicing,
        State::Routing,
        State::InProgress,
        State::Verifying,
    ] {
        store.transition("PARENT", state, None).await.unwrap();
    }
    let early = store
        .transition("PARENT", State::Done, None)
        .await
        .unwrap_err();
    assert!(early.to_string().contains(&child.task_id), "{early}");

    let parent = Workspace::acquire(dir.path(), "PARENT", WorkspaceMode::Branch)
        .await
        .unwrap();
    let work = Workspace::acquire(dir.path(), &child.task_id, WorkspaceMode::Worktree)
        .await
        .unwrap();
    let mut task = store.get(&child.task_id).await.unwrap();
    task.workspace = Some(work.path.to_string_lossy().into_owned());
    store.save(&task).await.unwrap();
    std::fs::write(work.path.join("part.txt"), "part").unwrap();
    finish(&store, &child.task_id).await;
    assert!(service.require_integrated("PARENT", &parent).await.is_err());
    git(&work.path, &["add", "part.txt"]);
    git(&work.path, &["commit", "--quiet", "-m", "part"]);
    assert!(service.require_integrated("PARENT", &parent).await.is_err());
    git(
        dir.path(),
        &["merge", "--quiet", &format!("waveos/{}", child.task_id)],
    );
    service.require_integrated("PARENT", &parent).await.unwrap();
    store.transition("PARENT", State::Done, None).await.unwrap();
}

#[tokio::test]
async fn canceling_the_parent_cancels_children_and_fences_new_ones() {
    let (dir, store, service, run) = fixture().await;
    let child = service.spawn(&run, request("a", 10)).await.unwrap();
    cancel_task(dir.path(), &store, "PARENT").await.unwrap();
    assert_eq!(
        store.get(&child.task_id).await.unwrap().state,
        State::Canceled
    );
    let fenced = service.spawn(&run, request("b", 10)).await.unwrap_err();
    assert_eq!(fenced.kind(), ErrorKind::Conflict);
    assert_eq!(service.join(&run).await.unwrap().pending, 0);
}

async fn publish(store: &Store, id: &str, tools: &[&str]) {
    let mut model = Config::default().model(Tier::Deep).clone();
    model.transport = Transport::Acp;
    model.command = vec!["true".into()];
    let mut definition = AgentDefinition::new(id, id, model);
    definition.tool_policy.allowed = Some(tools.iter().map(|tool| (*tool).to_owned()).collect());
    AgentService::new(store.clone())
        .publish("", definition, None)
        .await
        .unwrap();
}

#[tokio::test]
async fn handoff_needs_confirmation_and_never_widens_authority() {
    let (dir, store, _service, run) = fixture().await;
    let mut config = Config::default();
    config.policy.strict_budget = false;
    publish(&store, "narrow", &["read"]).await;
    publish(&store, "wide", &["read", "write"]).await;
    let sessions = SessionService::new(store.clone());
    let session = sessions.ensure(&run).await.unwrap();
    let turn = sessions
        .prompt(&session.id, TurnInput::new("investigate the failure"))
        .await
        .unwrap();
    sessions.complete(&turn.id, None).await.unwrap();
    let runs = RunService::new(store.clone());
    runs.annotate(
        &run,
        &serde_json::json!({"agent":{"policy":{"allowed_tools":["read"]}}}),
        &dir.path().to_string_lossy(),
    )
    .await
    .unwrap();
    let handoffs = HandoffService::new(dir.path().to_owned(), config, store.clone());
    assert!(handoffs.prepare(&session.id, "narrow").await.is_err());
    runs.finish(&run, RunOutcome::Failed).await.unwrap();
    let mut task = store.get("PARENT").await.unwrap();
    task.permission_pending = Some("pending-hash".into());
    task.approved_tools = vec!["approved-hash".into()];
    task.spent_micros = 400;
    store.save(&task).await.unwrap();

    let widened = handoffs.prepare(&session.id, "wide").await.unwrap_err();
    assert!(widened.to_string().contains("widen"), "{widened}");
    let preview = handoffs.prepare(&session.id, "narrow").await.unwrap();
    assert!(preview.context.contains("investigate the failure"));
    assert!(!preview.native_resume);
    assert_eq!(preview.unresolved_approvals, ["pending-hash"]);
    assert_eq!(store.get("PARENT").await.unwrap().agent, None);
    assert!(handoffs.confirm("0000").await.is_err());

    let confirmed = handoffs.confirm(&preview.digest).await.unwrap();
    assert_eq!(confirmed.status, HandoffStatus::Confirmed);
    let after = store.get("PARENT").await.unwrap();
    assert_eq!(after.agent.as_deref(), Some("narrow"));
    assert_eq!(after.spent_micros, 400);
    assert_eq!(after.cost_ceiling_micros, 1000);
    assert!(after.approved_tools.is_empty());
    assert!(after.permission_pending.is_none());

    let next = runs.start("PARENT", "second").await.unwrap();
    let target = sessions.ensure(&next.id).await.unwrap();
    let delivered = handoffs.deliver("PARENT", &target.id).await.unwrap();
    assert!(delivered.unwrap().contains("investigate the failure"));
    let record = handoffs.get(&confirmed.id).await.unwrap();
    assert_eq!(record.status, HandoffStatus::Delivered);
    assert_eq!(record.target_session_id, Some(target.id));
}

#[tokio::test]
async fn links_pair_each_parent_with_its_children_in_order() {
    let (_dir, _store, service, run) = fixture().await;
    assert!(service.links().await.unwrap().is_empty());
    let first = service.spawn(&run, request("a", 100)).await.unwrap();
    let second = service.spawn(&run, request("b", 100)).await.unwrap();
    let pairs: Vec<_> = service
        .links()
        .await
        .unwrap()
        .into_iter()
        .map(|link| (link.parent_task_id, link.child_task_id))
        .collect();
    assert_eq!(
        pairs,
        [
            ("PARENT".to_string(), first.task_id),
            ("PARENT".to_string(), second.task_id),
        ]
    );
}
