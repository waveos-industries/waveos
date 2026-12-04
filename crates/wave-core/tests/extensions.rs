#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use std::{collections::BTreeMap, path::Path, time::Duration};
use wave_core::{
    config::Trust,
    extensions::{
        self,
        cache::hash_tree,
        lifecycle::{
            self, InstallRequest, PreviewRequest, UpdateRequest, batch_update, install,
            preview_install, remove, update,
        },
        manifest::Format,
        resolve::resolve_for_profile,
        runtime::{ExtensionProcess, MAX_RESTART_FAILURES, SubprocessSpec, Supervisor},
        trust::Tier,
    },
    store::Store,
};

fn create_agent_plugin(dir: &Path, name: &str, version: &str) {
    std::fs::create_dir_all(dir.join(".claude-plugin")).unwrap();
    std::fs::create_dir_all(dir.join("skills/lint")).unwrap();
    std::fs::create_dir_all(dir.join("commands")).unwrap();
    std::fs::write(
        dir.join("skills/lint/SKILL.md"),
        "# Lint Skill\nRun cargo clippy cleanly.\n",
    )
    .unwrap();
    std::fs::write(
        dir.join(".claude-plugin/plugin.json"),
        serde_json::json!({
            "name": name,
            "version": version,
            "description": "Portable test plugin",
            "commands": ["commands/foo.md"],
            "mcpServers": {
                "docs": {
                    "command": "node",
                    "args": ["${CLAUDE_PLUGIN_ROOT}/server.js"],
                    "env": {
                        "DOCS_TOKEN": "${WAVE_TEST_DOCS_TOKEN}"
                    }
                }
            }
        })
        .to_string(),
    )
    .unwrap();
}

fn create_wave_extension(dir: &Path, name: &str, version: &str, skill_path: &str) {
    std::fs::create_dir_all(dir.join("skills/guide")).unwrap();
    std::fs::write(
        dir.join("skills/guide/SKILL.md"),
        "# Guide\nUse structured commits.\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("extension.toml"),
        format!(
            r#"name = "{name}"
version = "{version}"
description = "Native wave extension"

[[inputs]]
id = "api_token"
label = "API Token"
type = "secret"
required = true

[[skills]]
name = "guide"
path = "{skill_path}"

[[mcp_servers]]
name = "search"
transport = "http"
url = "https://example.invalid/mcp"

[mcp_servers.headers]
Authorization = "Bearer {{input:api_token}}"
"#
        ),
    )
    .unwrap();
}

#[test]
fn parses_agent_plugin_with_diagnostics_and_blocks_path_traversal() {
    let plugin_dir = tempfile::tempdir().unwrap();
    create_agent_plugin(plugin_dir.path(), "portable-docs", "1.0.0");
    let manifest = extensions::load(plugin_dir.path()).unwrap();
    assert_eq!(manifest.format, Format::AgentPlugin);
    assert_eq!(manifest.skills.len(), 1);
    assert_eq!(manifest.mcp_servers.len(), 1);
    assert!(
        manifest
            .diagnostics
            .iter()
            .any(|d| d.component == "commands")
    );

    let bad_dir = tempfile::tempdir().unwrap();
    create_wave_extension(bad_dir.path(), "bad-ext", "1.0.0", "../escape");
    assert!(extensions::load(bad_dir.path()).is_err());
}

#[tokio::test]
async fn trust_gate_digest_and_full_lifecycle_across_profiles() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::open(root.path()).await.unwrap();
    store.create_profile("work", "Work").await.unwrap();

    let pkg_v1 = tempfile::tempdir().unwrap();
    create_wave_extension(pkg_v1.path(), "search-ext", "1.0.0", "skills/guide");
    let source_v1 = pkg_v1.path().to_string_lossy().into_owned();

    let preview = preview_install(
        root.path(),
        &PreviewRequest {
            source: source_v1.clone(),
            tier: Tier::Unverified,
            expected_digest: None,
        },
    )
    .await
    .unwrap();
    assert!(preview.requires_unverified_opt_in);
    assert_eq!(preview.manifest.name, "search-ext");

    let blocked = install(
        root.path(),
        &store,
        &Trust {
            allow_unverified: false,
        },
        &InstallRequest {
            source: source_v1.clone(),
            tier: Tier::Unverified,
            origin_source: "local".into(),
            origin_entry: "search-ext".into(),
            expected_digest: None,
            confirm_review_digest: Some(preview.review_digest.clone()),
            allow_unverified: true,
            profile_id: "default".into(),
            enabled: true,
            inputs: BTreeMap::new(),
        },
    )
    .await;
    assert!(blocked.is_err());

    let bad_digest = install(
        root.path(),
        &store,
        &Trust {
            allow_unverified: true,
        },
        &InstallRequest {
            source: source_v1.clone(),
            tier: Tier::Official,
            origin_source: "local".into(),
            origin_entry: "search-ext".into(),
            expected_digest: Some("0".repeat(64)),
            confirm_review_digest: Some(preview.review_digest.clone()),
            allow_unverified: false,
            profile_id: "default".into(),
            enabled: true,
            inputs: BTreeMap::new(),
        },
    )
    .await;
    assert!(bad_digest.is_err());

    let mut inputs = BTreeMap::new();
    inputs.insert("api_token".into(), "WAVE_EXT_SEARCH_TOKEN".into());
    let installed = install(
        root.path(),
        &store,
        &Trust {
            allow_unverified: true,
        },
        &InstallRequest {
            source: source_v1.clone(),
            tier: Tier::Official,
            origin_source: "local".into(),
            origin_entry: "search-ext".into(),
            expected_digest: Some(hash_tree(pkg_v1.path()).unwrap()),
            confirm_review_digest: Some(preview.review_digest.clone()),
            allow_unverified: false,
            profile_id: "default".into(),
            enabled: true,
            inputs: inputs.clone(),
        },
    )
    .await
    .unwrap();
    assert!(!installed.attached_only);
    assert!(installed.enabled);

    let attached = install(
        root.path(),
        &store,
        &Trust {
            allow_unverified: true,
        },
        &InstallRequest {
            source: source_v1,
            tier: Tier::Official,
            origin_source: "local".into(),
            origin_entry: "search-ext".into(),
            expected_digest: None,
            confirm_review_digest: Some(preview.review_digest.clone()),
            allow_unverified: false,
            profile_id: "work".into(),
            enabled: false,
            inputs,
        },
    )
    .await
    .unwrap();
    assert!(attached.attached_only);
    assert!(store.is_enabled("search-ext", "default").await.unwrap());
    assert!(!store.is_enabled("search-ext", "work").await.unwrap());

    let work_resolved = resolve_for_profile(&store, "work").await.unwrap();
    assert!(work_resolved.mcp_servers.is_empty());
    assert!(work_resolved.skills.is_empty());

    let pkg_v2 = tempfile::tempdir().unwrap();
    create_wave_extension(pkg_v2.path(), "search-ext", "2.0.0", "skills/guide");
    let updated = update(
        root.path(),
        &store,
        &Trust::default(),
        "search-ext",
        &UpdateRequest {
            source: pkg_v2.path().to_string_lossy().into_owned(),
            tier: Tier::Official,
            expected_digest: None,
            confirm_review_digest: None,
            allow_unverified: false,
        },
    )
    .await
    .unwrap();
    assert_eq!(updated.extension.version, "2.0.0");

    let bad_pkg = tempfile::tempdir().unwrap();
    create_wave_extension(bad_pkg.path(), "wrong-name", "3.0.0", "skills/guide");
    let batch = batch_update(
        root.path(),
        &store,
        &Trust::default(),
        &[
            (
                "search-ext".into(),
                UpdateRequest {
                    source: bad_pkg.path().to_string_lossy().into_owned(),
                    tier: Tier::Official,
                    expected_digest: None,
                    confirm_review_digest: None,
                    allow_unverified: false,
                },
            ),
            (
                "missing-ext".into(),
                UpdateRequest {
                    source: pkg_v2.path().to_string_lossy().into_owned(),
                    tier: Tier::Official,
                    expected_digest: None,
                    confirm_review_digest: None,
                    allow_unverified: false,
                },
            ),
        ],
    )
    .await;
    assert_eq!(batch.len(), 2);
    assert_eq!(batch[0].status, "failed");
    assert_eq!(
        store.extension("search-ext").await.unwrap().version,
        "2.0.0"
    );

    let deleted_pkg = remove(root.path(), &store, "search-ext", "work")
        .await
        .unwrap();
    assert!(!deleted_pkg);
    assert!(store.find_extension("search-ext").await.unwrap().is_some());

    let deleted_pkg = remove(root.path(), &store, "search-ext", "default")
        .await
        .unwrap();
    assert!(deleted_pkg);
    assert!(store.find_extension("search-ext").await.unwrap().is_none());
}

#[tokio::test]
async fn subprocess_runtime_handshake_tools_host_api_and_supervisor_cap() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("ext.py");
    std::fs::write(
        &script,
        r#"import sys, json, os
for line in sys.stdin:
    req = json.loads(line)
    m = req.get("method")
    rid = req.get("id")
    if m == "initialize":
        res = {"accepted_capabilities": ["tool.provider"], "implemented_methods": ["provide_tools", "tools/call", "health"]}
    elif m == "provide_tools":
        res = {"tools": [{"name": "echo_env", "description": "Echo env", "input_schema": {"type": "object"}}]}
    elif m == "tools/call":
        print(json.dumps({"jsonrpc": "2.0", "id": 900, "method": "observe/health", "params": {}}), flush=True)
        health_reply = json.loads(sys.stdin.readline())
        print(json.dumps({"jsonrpc": "2.0", "id": 901, "method": "tasks/delete", "params": {}}), flush=True)
        denied_reply = json.loads(sys.stdin.readline())
        res = {
            "health_ok": health_reply.get("result", {}).get("ok", False),
            "denied_code": denied_reply.get("error", {}).get("code"),
            "custom_env": os.environ.get("WAVE_EXT_CUSTOM", ""),
            "leaked_env": os.environ.get("WAVE_UNRELATED_SECRET", ""),
        }
    elif m == "health":
        res = {"status": "ok"}
    elif m == "shutdown":
        print(json.dumps({"jsonrpc": "2.0", "id": rid, "result": {}}), flush=True)
        break
    else:
        res = {}
    if rid is not None:
        print(json.dumps({"jsonrpc": "2.0", "id": rid, "result": res}), flush=True)
"#,
    )
    .unwrap();

    let mut env = BTreeMap::new();
    env.insert("WAVE_EXT_CUSTOM".into(), "present".into());
    let spec = SubprocessSpec {
        name: "fixture-ext".into(),
        version: "0.1.0".into(),
        source_tier: "official".into(),
        command: vec!["python3".into(), script.to_string_lossy().into_owned()],
        cwd: dir.path().to_path_buf(),
        env,
        secret_env: BTreeMap::new(),
        provides: vec!["tool.provider".into()],
        granted_permissions: vec!["observe/health".into()],
        timeout: Duration::from_secs(5),
    };

    let mut process = ExtensionProcess::spawn(&spec).await.unwrap();
    assert_eq!(
        process.initialized.accepted_capabilities,
        vec!["tool.provider"]
    );
    let tools = process.provide_tools().await.unwrap();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].name, "echo_env");

    let call = process
        .call_tool("echo_env", serde_json::json!({}))
        .await
        .unwrap();
    assert_eq!(call["health_ok"], true);
    assert_eq!(call["denied_code"], -32001);
    assert_eq!(call["custom_env"], "present");
    assert_eq!(call["leaked_env"], "");
    assert_eq!(process.health().await.unwrap()["status"], "ok");
    process.shutdown().await.unwrap();

    let bad_spec = SubprocessSpec {
        command: vec!["false".into()],
        ..spec
    };
    let mut supervisor = Supervisor::new(bad_spec);
    for _ in 0..MAX_RESTART_FAILURES {
        assert!(supervisor.start().await.is_err());
    }
    assert_eq!(supervisor.failures(), MAX_RESTART_FAILURES);
    let capped = supervisor.start().await.err().unwrap();
    assert!(capped.to_string().contains("maximum restart failures"));
}

#[tokio::test]
async fn list_views_reports_profile_enablement_and_missing_inputs() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::open(root.path()).await.unwrap();
    let pkg = tempfile::tempdir().unwrap();
    create_wave_extension(pkg.path(), "needs-key", "1.0.0", "skills/guide");
    let res = install(
        root.path(),
        &store,
        &Trust::default(),
        &InstallRequest {
            source: pkg.path().to_string_lossy().into_owned(),
            tier: Tier::Official,
            origin_source: "local".into(),
            origin_entry: "needs-key".into(),
            expected_digest: None,
            confirm_review_digest: None,
            allow_unverified: false,
            profile_id: "default".into(),
            enabled: true,
            inputs: BTreeMap::new(),
        },
    )
    .await
    .unwrap();
    assert!(!res.enabled);
    assert_eq!(res.missing_required_inputs, vec!["api_token"]);
    let views = lifecycle::list_views(&store, "default").await.unwrap();
    assert_eq!(views.len(), 1);
    assert!(!views[0].enabled_for_active);
    assert_eq!(views[0].missing_required_inputs, vec!["api_token"]);
}
