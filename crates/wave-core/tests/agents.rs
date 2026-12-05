#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use std::{collections::BTreeMap, path::Path, process::Command};
use wave_core::{
    ErrorKind,
    agents::{AgentDefinition, AgentService, Enforcement, ToolPolicy},
    config::{Config, Model, Transport, Trust},
    domain::{State, Task},
    engine::Engine,
    extensions::{
        lifecycle::{self, InstallRequest, PreviewRequest},
        trust::Tier as TrustTier,
    },
    runs::RunService,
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

fn definition(id: &str, command: &[&str]) -> AgentDefinition {
    let mut definition = AgentDefinition::new(
        id,
        "Fixture agent",
        Model {
            command: command.iter().map(|part| (*part).to_owned()).collect(),
            ..Default::default()
        },
    );
    definition.instructions = "Prefer small changes".into();
    definition
}

fn advisory_config() -> Config {
    let mut config = Config::default();
    config.policy.strict_budget = false;
    config.policy.require_red = false;
    config
}

async fn install_skill(root: &Path, store: &Store, package: &Path) {
    std::fs::create_dir_all(package.join("skills/guide")).unwrap();
    std::fs::write(
        package.join("skills/guide/SKILL.md"),
        "# Guide\nUse structured commits.\n",
    )
    .unwrap();
    std::fs::write(
        package.join("extension.toml"),
        "name = \"house\"\nversion = \"1.0.0\"\ndescription = \"fixture\"\n\n[[skills]]\nname = \"guide\"\npath = \"skills/guide\"\n",
    )
    .unwrap();
    let source = package.to_string_lossy().into_owned();
    let preview = lifecycle::preview_install(
        root,
        &PreviewRequest {
            source: source.clone(),
            tier: TrustTier::Unverified,
            expected_digest: None,
        },
    )
    .await
    .unwrap();
    lifecycle::install(
        root,
        store,
        &Trust {
            allow_unverified: true,
        },
        &InstallRequest {
            source,
            tier: TrustTier::Unverified,
            origin_source: "local".into(),
            origin_entry: "house".into(),
            expected_digest: None,
            confirm_review_digest: Some(preview.review_digest),
            allow_unverified: true,
            profile_id: "default".into(),
            enabled: true,
            inputs: BTreeMap::new(),
        },
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn publishing_is_versioned_and_rejects_conflicting_updates() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).await.unwrap();
    let agents = AgentService::new(store);
    let first = agents
        .publish("default", definition("builder", &["agent"]), None)
        .await
        .unwrap();
    assert_eq!(first.revision, 1);
    let recreated = agents
        .publish("default", definition("builder", &["agent"]), None)
        .await
        .unwrap_err();
    assert_eq!(recreated.kind(), ErrorKind::Conflict);
    let mut changed = definition("builder", &["agent"]);
    changed.name = "Renamed".into();
    let second = agents
        .publish("default", changed.clone(), Some(1))
        .await
        .unwrap();
    assert_eq!(second.revision, 2);
    assert_ne!(second.digest, first.digest);
    let stale = agents
        .publish("default", changed, Some(1))
        .await
        .unwrap_err();
    assert_eq!(stale.kind(), ErrorKind::Conflict);
    let mut invalid = definition("other", &["agent"]);
    invalid.skills = Some(vec!["not-a-reference".into()]);
    let rejected = agents.publish("default", invalid, None).await.unwrap_err();
    assert_eq!(rejected.kind(), ErrorKind::Invalid);
    assert_eq!(agents.history("default", "builder").await.unwrap().len(), 2);
    assert!(agents.get("work", "builder").await.unwrap().is_none());
    agents.archive("default", "builder").await.unwrap();
    assert!(agents.get("default", "builder").await.unwrap().is_none());
    assert_eq!(agents.history("default", "builder").await.unwrap().len(), 2);
}

#[tokio::test]
async fn migrated_custom_documents_keep_their_model() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).await.unwrap();
    store
        .put_document(
            "agents",
            "legacy",
            &serde_json::json!({"id":"legacy","name":"Legacy","description":"kept","tier":"fast",
                "model":{"transport":"openai","name":"model-x","command":[],"endpoint":"https://provider.example/v1","api_key_env":"WAVE_FIXTURE_LEGACY","input_micros_per_million":3,"output_micros_per_million":4,"max_output_tokens":99}}),
        )
        .await
        .unwrap();
    store.close().await;
    let reopened = Store::open(dir.path()).await.unwrap();
    assert!(reopened.documents("agents").await.unwrap().is_empty());
    reopened.create_profile("work", "Work").await.unwrap();
    let agents = AgentService::new(reopened);
    for profile in ["default", "work"] {
        let migrated = agents.get(profile, "legacy").await.unwrap().unwrap();
        assert_eq!(migrated.revision, 1);
        assert_eq!(migrated.definition.model.transport, Transport::Openai);
        assert_eq!(migrated.definition.model.name, "model-x");
        assert_eq!(migrated.definition.model.max_output_tokens, 99);
        assert_eq!(migrated.definition.description, "kept");
    }
}

#[tokio::test]
async fn missing_skills_fail_before_the_provider_is_called() {
    let dir = repo();
    let marker = dir.path().join("called");
    let store = Store::open(dir.path()).await.unwrap();
    let mut agent = definition("builder", &["sh", "-c"]);
    agent
        .model
        .command
        .push(format!("touch {}", marker.display()));
    agent.skills = Some(vec!["house/missing".into()]);
    AgentService::new(store.clone())
        .publish("default", agent, None)
        .await
        .unwrap();
    let mut task = Task::new("TASK-1".into(), "implement".into(), 1000, 1000);
    task.verify = vec!["true".into()];
    task.agent = Some("builder".into());
    store.insert(&task).await.unwrap();
    Engine::new(dir.path().to_owned(), advisory_config(), store.clone())
        .run("TASK-1")
        .await
        .unwrap();
    let task = store.get("TASK-1").await.unwrap();
    assert_eq!(task.state, State::NeedsYou);
    assert!(task.reason.unwrap().contains("house/missing"));
    assert!(!marker.exists());
}

#[tokio::test]
async fn run_snapshot_stays_stable_after_agent_and_resource_changes() {
    let dir = repo();
    let package = tempfile::tempdir().unwrap();
    let fixture = tempfile::tempdir().unwrap();
    let script = fixture.path().join("agent.py");
    std::fs::write(
        &script,
        r#"import sys,json,pathlib
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if m=='initialize':v={'protocolVersion':1}
 elif m=='session/new':v={'sessionId':'s1'}
 elif m=='session/prompt':
  pathlib.Path(sys.argv[1]).write_text(r['params']['prompt'][0]['text']);v={'stopReason':'end_turn'}
 else:v={}
 if 'id' in r:print(json.dumps({'jsonrpc':'2.0','id':r['id'],'result':v}),flush=True)
"#,
    )
    .unwrap();
    let store = Store::open(dir.path()).await.unwrap();
    install_skill(dir.path(), &store, package.path()).await;
    let captured = fixture.path().join("prompt.txt");
    let mut agent = definition(
        "builder",
        &[
            "python3",
            &script.to_string_lossy(),
            &captured.to_string_lossy(),
        ],
    );
    agent.skills = Some(vec!["house/guide".into()]);
    agent.limits.max_attempts = Some(1);
    let agents = AgentService::new(store.clone());
    agents
        .publish("default", agent.clone(), None)
        .await
        .unwrap();
    let mut task = Task::new("TASK-1".into(), "implement".into(), 1000, 1000);
    task.verify = vec!["false".into()];
    task.agent = Some("builder".into());
    store.insert(&task).await.unwrap();
    Engine::new(dir.path().to_owned(), advisory_config(), store.clone())
        .run("TASK-1")
        .await
        .unwrap();
    let prompt = std::fs::read_to_string(&captured).unwrap();
    assert!(prompt.contains("Prefer small changes"));
    assert!(prompt.contains("house/guide"));
    assert_eq!(store.get("TASK-1").await.unwrap().attempts, 1);
    let run = RunService::new(store.clone())
        .list("TASK-1")
        .await
        .unwrap()
        .remove(0);
    let before = run.config_snapshot.unwrap();
    assert_eq!(before["agent"]["revision"], 1);
    assert_eq!(before["agent"]["resources"][0]["reference"], "house/guide");
    assert_eq!(
        before["agent"]["resources"][0]["digest"]
            .as_str()
            .unwrap()
            .len(),
        64
    );
    agent.instructions = "Changed".into();
    agents.publish("default", agent, Some(1)).await.unwrap();
    agents.archive("default", "builder").await.unwrap();
    let after = RunService::new(store)
        .get(&run.id)
        .await
        .unwrap()
        .config_snapshot
        .unwrap();
    assert_eq!(before, after);
}

#[tokio::test]
async fn agents_cannot_expand_workspace_policy() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).await.unwrap();
    let agents = AgentService::new(store);
    let mut config = Config::default();
    config.policy.max_attempts = 2;
    config.policy.timeout_secs = 60;
    let mut greedy = definition("greedy", &["agent"]);
    greedy.limits.max_attempts = Some(9);
    greedy.limits.timeout_secs = Some(30);
    agents.publish("default", greedy, None).await.unwrap();
    let resolved = agents.resolve("default", "greedy", &config).await.unwrap();
    assert_eq!(resolved.policy.max_attempts, 2);
    assert_eq!(resolved.policy.timeout_secs, 30);
    assert!(resolved.policy.strict_budget);
    assert_eq!(resolved.policy.tools, Enforcement::NotRestricted);

    let mut restricted = definition("restricted", &["agent"]);
    restricted.tool_policy = ToolPolicy {
        allowed: Some(vec!["read_*".into()]),
        required: false,
    };
    agents
        .publish("default", restricted.clone(), None)
        .await
        .unwrap();
    let advisory = agents
        .resolve("default", "restricted", &config)
        .await
        .unwrap();
    assert_eq!(advisory.policy.tools, Enforcement::Advisory);
    assert!(
        advisory
            .diagnostics
            .iter()
            .any(|note| note.contains("advisory"))
    );
    restricted.tool_policy.required = true;
    agents
        .publish("default", restricted.clone(), Some(1))
        .await
        .unwrap();
    let refused = agents
        .resolve("default", "restricted", &config)
        .await
        .unwrap_err();
    assert_eq!(refused.kind(), ErrorKind::Invalid);
    restricted.model = Model {
        transport: Transport::Openai,
        ..Default::default()
    };
    agents
        .publish("default", restricted, Some(2))
        .await
        .unwrap();
    let enforced = agents
        .resolve("default", "restricted", &config)
        .await
        .unwrap();
    assert_eq!(enforced.policy.tools, Enforcement::Enforced);
}
