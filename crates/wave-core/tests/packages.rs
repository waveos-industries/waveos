#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use std::{collections::BTreeMap, path::Path};
use wave_core::{
    agents::AgentService,
    config::{Config, Trust},
    connections::ConnectionService,
    domain::Task,
    extensions::{
        self,
        lifecycle::{
            InstallRequest, PreviewRequest, UpdateRequest, install, preview_install, remove, update,
        },
        secrets::SecretStore,
        trust::Tier,
    },
    loops::LoopService,
    runs::RunService,
    store::Store,
};

fn package(version: &str, instructions: &str, extra: &[&str]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let mut manifest = format!(
        "schema_version = 2\nname = \"kit\"\nversion = \"{version}\"\ndescription = \"Kit\"\n\n[[skills]]\nname = \"guide\"\npath = \"skills/guide\"\n\n[[agents]]\nname = \"builder\"\npath = \"builder.json\"\n\n[[loops]]\nname = \"green\"\npath = \"green.json\"\n"
    );
    for name in extra {
        manifest.push_str(&format!(
            "\n[[agents]]\nname = \"{name}\"\npath = \"builder.json\"\n"
        ));
    }
    std::fs::write(dir.path().join("extension.toml"), manifest).unwrap();
    std::fs::create_dir_all(dir.path().join("skills/guide")).unwrap();
    std::fs::write(dir.path().join("skills/guide/SKILL.md"), "# Guide\n").unwrap();
    std::fs::write(
        dir.path().join("builder.json"),
        format!(
            r#"{{"name":"Builder","tier":"deep","model":{{"command":["agent"]}},"instructions":"{instructions}","skills":["kit/guide"],"connections":["work"]}}"#
        ),
    )
    .unwrap();
    std::fs::write(
        dir.path().join("green.json"),
        r#"{"name":"Green","prompt":"keep it green","verify":["true"],"agent":"builder","cost_ceiling_micros":1000,"token_budget":1000}"#,
    )
    .unwrap();
    dir
}

fn request(source: &Path, digest: Option<String>) -> InstallRequest {
    InstallRequest {
        source: source.to_string_lossy().into_owned(),
        tier: Tier::Official,
        origin_source: "local".into(),
        origin_entry: "kit".into(),
        expected_digest: None,
        confirm_review_digest: digest,
        allow_unverified: false,
        profile_id: "default".into(),
        enabled: true,
        inputs: BTreeMap::new(),
    }
}

fn upgrade(source: &Path, digest: Option<String>) -> UpdateRequest {
    UpdateRequest {
        source: source.to_string_lossy().into_owned(),
        tier: Tier::Official,
        expected_digest: None,
        confirm_review_digest: digest,
        allow_unverified: false,
    }
}

async fn preview(root: &Path, source: &Path) -> extensions::lifecycle::PreviewResponse {
    preview_install(
        root,
        &PreviewRequest {
            source: source.to_string_lossy().into_owned(),
            tier: Tier::Official,
            expected_digest: None,
        },
    )
    .await
    .unwrap()
}

#[test]
fn incompatible_or_unsafe_packages_are_rejected() {
    let cases = [
        ("schema_version = 3\n", "", "schema"),
        (
            "schema_version = 2\nrequires_waveos = \"99.0.0\"\n",
            "",
            "99.0.0",
        ),
        (
            "",
            "[[agents]]\nname = \"a\"\npath = \"a.json\"\n",
            "schema_version",
        ),
        (
            "schema_version = 2\n",
            "[[agents]]\nname = \"a\"\npath = \"a.json\"\n[[agents]]\nname = \"a\"\npath = \"a.json\"\n",
            "Duplicate",
        ),
        (
            "schema_version = 2\n",
            "[[agents]]\nname = \"a\"\npath = \"../outside.json\"\n",
            "inside",
        ),
    ];
    for (header, resources, expected) in cases {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("a.json"),
            r#"{"name":"A","model":{"command":["agent"]}}"#,
        )
        .unwrap();
        std::fs::write(
            dir.path().join("extension.toml"),
            format!("{header}name = \"bad\"\nversion = \"1.0.0\"\n{resources}"),
        )
        .unwrap();
        let error = extensions::load(dir.path()).unwrap_err().to_string();
        assert!(error.contains(expected), "{expected}: {error}");
    }
}

#[tokio::test]
async fn consent_covers_content_and_installation_never_connects_accounts() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::open(root.path()).await.unwrap();
    let source = package("1.0.0", "Keep it small", &[]);
    let reviewed = preview(root.path(), source.path()).await;
    assert_eq!(reviewed.required_connections, ["work"]);
    std::fs::write(
        source.path().join("skills/guide/SKILL.md"),
        "# Guide\nswapped\n",
    )
    .unwrap();
    let swapped = install(
        root.path(),
        &store,
        &Trust::default(),
        &request(source.path(), Some(reviewed.review_digest)),
    )
    .await;
    assert!(swapped.is_err());
    assert!(store.extensions().await.unwrap().is_empty());
    let reviewed = preview(root.path(), source.path()).await;
    install(
        root.path(),
        &store,
        &Trust::default(),
        &request(source.path(), Some(reviewed.review_digest)),
    )
    .await
    .unwrap();
    let agents = AgentService::new(store.clone());
    let agent = agents.get("default", "kit-builder").await.unwrap().unwrap();
    assert_eq!(agent.definition.instructions, "Keep it small");
    let loops = LoopService::new(root.path().to_owned(), Config::default(), store.clone());
    let green = loops.definition("kit-green").await.unwrap();
    assert_eq!(green.definition.agent.as_deref(), Some("kit-builder"));
    let connections = ConnectionService::new(store.clone(), SecretStore::memory());
    assert!(connections.list("default").await.unwrap().is_empty());
    assert!(loops.list().await.unwrap().is_empty());
}

#[tokio::test]
async fn failed_or_unapproved_updates_keep_the_previous_resources() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::open(root.path()).await.unwrap();
    let first = package("1.0.0", "first", &[]);
    install(
        root.path(),
        &store,
        &Trust::default(),
        &request(first.path(), None),
    )
    .await
    .unwrap();
    let second = package("2.0.0", "second", &["extra"]);
    let unapproved = update(
        root.path(),
        &store,
        &Trust::default(),
        "kit",
        &upgrade(second.path(), None),
    )
    .await
    .unwrap_err();
    assert!(unapproved.to_string().contains("kit-extra"), "{unapproved}");
    let agents = AgentService::new(store.clone());
    let mine = agents
        .get("default", "kit-builder")
        .await
        .unwrap()
        .unwrap()
        .definition;
    let mut taken = mine.clone();
    taken.id = "kit-extra".into();
    agents.publish("default", taken, None).await.unwrap();
    let digest = preview(root.path(), second.path()).await.review_digest;
    let conflicting = update(
        root.path(),
        &store,
        &Trust::default(),
        "kit",
        &upgrade(second.path(), Some(digest.clone())),
    )
    .await;
    assert!(conflicting.is_err());
    assert_eq!(store.extension("kit").await.unwrap().version, "1.0.0");
    let current = agents.get("default", "kit-builder").await.unwrap().unwrap();
    assert_eq!(current.definition.instructions, "first");
    assert_eq!(current.revision, 1);
    assert!(Path::new(&store.extension("kit").await.unwrap().root_path).is_dir());
    agents.archive("default", "kit-extra").await.unwrap();
    update(
        root.path(),
        &store,
        &Trust::default(),
        "kit",
        &upgrade(second.path(), Some(digest)),
    )
    .await
    .unwrap();
    let current = agents.get("default", "kit-builder").await.unwrap().unwrap();
    assert_eq!(current.definition.instructions, "second");
}

#[tokio::test]
async fn active_runs_keep_their_files_and_pending_work_blocks_uninstall() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::open(root.path()).await.unwrap();
    let first = package("1.0.0", "first", &[]);
    let installed = install(
        root.path(),
        &store,
        &Trust::default(),
        &request(first.path(), None),
    )
    .await
    .unwrap();
    let mut task = Task::new("TASK-1".into(), "use the kit".into(), 1000, 1000);
    task.agent = Some("kit-builder".into());
    store.insert(&task).await.unwrap();
    RunService::new(store.clone())
        .start("TASK-1", "request-1")
        .await
        .unwrap();
    let second = package("2.0.0", "second", &[]);
    let digest = preview(root.path(), second.path()).await.review_digest;
    update(
        root.path(),
        &store,
        &Trust::default(),
        "kit",
        &upgrade(second.path(), Some(digest)),
    )
    .await
    .unwrap();
    assert!(Path::new(&installed.extension.root_path).is_dir());
    let blocked = remove(root.path(), &store, "kit", "default")
        .await
        .unwrap_err();
    assert!(blocked.to_string().contains("TASK-1"), "{blocked}");
    let mut task = store.get("TASK-1").await.unwrap();
    task.state = wave_core::domain::State::Canceled;
    store.save(&task).await.unwrap();
    remove(root.path(), &store, "kit", "default").await.unwrap();
    let agents = AgentService::new(store.clone());
    assert!(
        agents
            .get("default", "kit-builder")
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        agents
            .history("default", "kit-builder")
            .await
            .unwrap()
            .len(),
        2
    );
    let loops = LoopService::new(root.path().to_owned(), Config::default(), store.clone());
    assert!(loops.definitions().await.unwrap().is_empty());
    assert!(loops.start("kit-green", "request-1").await.is_err());
}
