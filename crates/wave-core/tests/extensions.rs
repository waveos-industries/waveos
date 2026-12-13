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
        manifest::{Format, InputKind, MAX_SKILLS, Transport},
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

#[tokio::test]
async fn resolves_secret_store_refs_and_redacts_secret_values() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::open(root.path()).await.unwrap();
    let pkg = tempfile::tempdir().unwrap();
    create_wave_extension(pkg.path(), "secret-ext", "1.0.0", "skills/guide");

    let secrets = wave_core::extensions::secrets::SecretStore::memory();
    let secret_ref =
        wave_core::extensions::secrets::secret_ref_for("default", "secret-ext", "api_token")
            .unwrap();
    let key = wave_core::extensions::secrets::strip_secret_ref(&secret_ref).unwrap();
    secrets
        .set(key, "ghp_super_secret_token_12345")
        .await
        .unwrap();

    let mut inputs = BTreeMap::new();
    inputs.insert("api_token".into(), secret_ref.clone());
    let installed = install(
        root.path(),
        &store,
        &Trust::default(),
        &InstallRequest {
            source: pkg.path().to_string_lossy().into_owned(),
            tier: Tier::Official,
            origin_source: "local".into(),
            origin_entry: "secret-ext".into(),
            expected_digest: None,
            confirm_review_digest: None,
            allow_unverified: false,
            profile_id: "default".into(),
            enabled: true,
            inputs,
        },
    )
    .await
    .unwrap();
    assert!(installed.enabled);

    let stored_inputs = store
        .extension_inputs("secret-ext", "default")
        .await
        .unwrap();
    assert_eq!(stored_inputs.len(), 1);
    assert_eq!(stored_inputs[0].value, secret_ref);
    assert!(
        !stored_inputs[0]
            .value
            .contains("ghp_super_secret_token_12345")
    );

    let resolved = wave_core::extensions::resolve::resolve_for_profile_with_secrets(
        &store, "default", &secrets,
    )
    .await
    .unwrap();
    assert_eq!(resolved.mcp_servers.len(), 1);
    match &resolved.mcp_servers[0] {
        wave_acp::McpServer::Http { headers, .. } => {
            assert!(
                headers.iter().any(
                    |(k, v)| k == "Authorization" && v == "Bearer ghp_super_secret_token_12345"
                )
            );
        }
        other => panic!("unexpected transport: {other:?}"),
    }
    let redacted = resolved.redact_text("leak: ghp_super_secret_token_12345 done");
    assert_eq!(redacted, "leak: [REDACTED] done");
}

#[tokio::test]
async fn probes_stdio_mcp_server_and_redacts_errors() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::open(root.path()).await.unwrap();
    let pkg = tempfile::tempdir().unwrap();
    std::fs::write(
        pkg.path().join("server.py"),
        r#"import sys, json, os
token = os.environ.get("TEST_TOKEN", "")
if token == "fail-secret-9999":
    sys.stderr.write(f"auth rejected for {token}\n")
    sys.exit(1)
for line in sys.stdin:
    msg = json.loads(line)
    method = msg.get("method")
    if method == "initialize":
        print(json.dumps({
            "jsonrpc": "2.0",
            "id": msg["id"],
            "result": {
                "protocolVersion": "2025-03-26",
                "serverInfo": {"name": "mock-github"},
                "capabilities": {"tools": {}}
            }
        }), flush=True)
    elif method == "tools/list":
        print(json.dumps({
            "jsonrpc": "2.0",
            "id": msg["id"],
            "result": {
                "tools": [
                    {"name": "list_repos", "description": "List repositories"},
                    {"name": "get_issue", "description": "Read an issue"}
                ]
            }
        }), flush=True)
"#,
    )
    .unwrap();
    std::fs::write(
        pkg.path().join("extension.toml"),
        r#"name = "mock-github"
version = "1.0.0"
description = "Mock stdio MCP"

[[inputs]]
id = "token"
label = "Token"
type = "secret"
required = true

[[mcp_servers]]
name = "github"
transport = "stdio"
command = ["python3", "{root}/server.py"]

[mcp_servers.env]
TEST_TOKEN = "{input:token}"
"#,
    )
    .unwrap();

    let secrets = wave_core::extensions::secrets::SecretStore::memory();
    let secret_ref =
        wave_core::extensions::secrets::secret_ref_for("default", "mock-github", "token").unwrap();
    let key = wave_core::extensions::secrets::strip_secret_ref(&secret_ref).unwrap();
    secrets.set(key, "ok-secret-1234").await.unwrap();

    let mut inputs = BTreeMap::new();
    inputs.insert("token".into(), secret_ref.clone());
    install(
        root.path(),
        &store,
        &Trust::default(),
        &InstallRequest {
            source: pkg.path().to_string_lossy().into_owned(),
            tier: Tier::Official,
            origin_source: "local".into(),
            origin_entry: "mock-github".into(),
            expected_digest: None,
            confirm_review_digest: None,
            allow_unverified: false,
            profile_id: "default".into(),
            enabled: true,
            inputs,
        },
    )
    .await
    .unwrap();

    let ok_probe = wave_core::extensions::mcp_probe::probe_extension(
        &store,
        "mock-github",
        "default",
        &secrets,
        Duration::from_secs(5),
    )
    .await
    .unwrap();
    assert!(ok_probe.ok);
    assert_eq!(ok_probe.servers.len(), 1);
    assert_eq!(
        ok_probe.servers[0].server_name.as_deref(),
        Some("mock-github")
    );
    assert_eq!(ok_probe.servers[0].tools.len(), 2);
    assert_eq!(ok_probe.servers[0].tools[0].name, "list_repos");

    secrets.set(key, "fail-secret-9999").await.unwrap();
    let fail_probe = wave_core::extensions::mcp_probe::probe_extension(
        &store,
        "mock-github",
        "default",
        &secrets,
        Duration::from_secs(5),
    )
    .await
    .unwrap();
    assert!(!fail_probe.ok);
    let err = fail_probe.servers[0].error.as_deref().unwrap();
    assert!(err.contains("[REDACTED]"));
    assert!(!err.contains("fail-secret-9999"));
}

#[tokio::test]
async fn oauth_pkce_status_injection_and_disconnect() {
    let challenge =
        wave_core::extensions::oauth::pkce_s256("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk");
    assert_eq!(challenge, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");

    let root = tempfile::tempdir().unwrap();
    let store = Store::open(root.path()).await.unwrap();
    let pkg = tempfile::tempdir().unwrap();
    std::fs::write(
        pkg.path().join("extension.toml"),
        r#"name = "linear-test"
version = "1.0.0"
description = "OAuth HTTP MCP"

[[mcp_servers]]
name = "linear"
transport = "http"
url = "https://mcp.linear.app/mcp"

[mcp_servers.auth]
method = "oauth"
registration = "dynamic"
"#,
    )
    .unwrap();

    install(
        root.path(),
        &store,
        &Trust::default(),
        &InstallRequest {
            source: pkg.path().to_string_lossy().into_owned(),
            tier: Tier::Official,
            origin_source: "local".into(),
            origin_entry: "linear-test".into(),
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

    let secrets = wave_core::extensions::secrets::SecretStore::memory();
    let initial =
        wave_core::extensions::oauth::status("default", "linear-test", "linear", &secrets)
            .await
            .unwrap();
    assert_eq!(initial.status, "disconnected");

    let stored = wave_core::extensions::oauth::StoredToken {
        access_token: "oauth_access_token_xyz987".into(),
        refresh_token: Some("oauth_refresh_xyz".into()),
        token_type: "Bearer".into(),
        expires_at: Some(wave_core::extensions::oauth::now_secs() + 3600),
        scopes: vec!["read".into()],
        token_endpoint: "https://mcp.linear.app/token".into(),
        client_id: "client-123".into(),
        client_secret: None,
        resource_url: "https://mcp.linear.app/mcp".into(),
    };
    let key = wave_core::extensions::oauth::token_key("default", "linear-test", "linear");
    secrets
        .set(&key, &serde_json::to_string(&stored).unwrap())
        .await
        .unwrap();

    let connected =
        wave_core::extensions::oauth::status("default", "linear-test", "linear", &secrets)
            .await
            .unwrap();
    assert_eq!(connected.status, "connected");
    assert_eq!(connected.client_id.as_deref(), Some("client-123"));
    assert!(connected.refreshable);

    let resolved = wave_core::extensions::resolve::resolve_extension_for_profile(
        &store,
        "linear-test",
        "default",
        &secrets,
    )
    .await
    .unwrap();
    match &resolved.mcp_servers[0] {
        wave_acp::McpServer::Http { headers, .. } => {
            assert!(
                headers
                    .iter()
                    .any(|(k, v)| k == "Authorization" && v == "Bearer oauth_access_token_xyz987")
            );
        }
        other => panic!("unexpected transport: {other:?}"),
    }
    assert_eq!(
        resolved.redact_text("token oauth_access_token_xyz987"),
        "token [REDACTED]"
    );

    wave_core::extensions::oauth::disconnect("default", "linear-test", "linear", &secrets)
        .await
        .unwrap();
    let after = wave_core::extensions::oauth::status("default", "linear-test", "linear", &secrets)
        .await
        .unwrap();
    assert_eq!(after.status, "disconnected");
}

#[tokio::test]
async fn failed_reference_lookup_never_prunes_installed_packages() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::open(root.path()).await.unwrap();
    let pkg = tempfile::tempdir().unwrap();
    create_wave_extension(pkg.path(), "kept", "1.0.0", "skills/guide");
    let request = |source: &Path| InstallRequest {
        source: source.to_string_lossy().into_owned(),
        tier: Tier::Official,
        origin_source: "local".into(),
        origin_entry: "kept".into(),
        expected_digest: None,
        confirm_review_digest: None,
        allow_unverified: false,
        profile_id: "default".into(),
        enabled: true,
        inputs: BTreeMap::new(),
    };
    let installed = install(root.path(), &store, &Trust::default(), &request(pkg.path()))
        .await
        .unwrap();
    let package = Path::new(&installed.extension.root_path).to_owned();
    assert!(package.is_dir());
    let pool = sqlx::SqlitePool::connect_with(
        sqlx::sqlite::SqliteConnectOptions::new().filename(root.path().join(".waveos/state.db")),
    )
    .await
    .unwrap();
    sqlx::query("ALTER TABLE extensions RENAME TO extensions_hidden")
        .execute(&pool)
        .await
        .unwrap();
    let broken = tempfile::tempdir().unwrap();
    std::fs::write(broken.path().join("README.md"), "not an extension").unwrap();
    let error = install(
        root.path(),
        &store,
        &Trust::default(),
        &request(broken.path()),
    )
    .await
    .err()
    .unwrap()
    .to_string();
    assert!(
        error.contains("Removing unused extension packages failed")
            || error.contains("no such table"),
        "{error}"
    );
    assert!(package.is_dir(), "installed package was pruned: {error}");
    pool.close().await;
}

#[test]
fn claude_manifest_wins_over_a_root_plugin_json() {
    let dir = tempfile::tempdir().unwrap();
    create_agent_plugin(dir.path(), "tool", "1.0.0");
    std::fs::write(
        dir.path().join("plugin.json"),
        serde_json::json!({"name": "tool", "version": "1.0.0"}).to_string(),
    )
    .unwrap();

    let manifest = extensions::load(dir.path()).unwrap();

    assert_eq!(manifest.mcp_servers.len(), 1);
}

#[test]
fn invalid_mcp_server_is_skipped_without_refusing_the_plugin() {
    let dir = tempfile::tempdir().unwrap();
    create_agent_plugin(dir.path(), "tool", "1.0.0");
    std::fs::write(
        dir.path().join(".claude-plugin/plugin.json"),
        serde_json::json!({
            "name": "tool",
            "mcpServers": {
                "good": {"type": "http", "url": "https://mcp.example/mcp"},
                "query": {"type": "http", "url": "https://mcp.example/mcp?key=1"},
                "variable": {"type": "http", "url": "${TOOL_URL}"},
                "plain": {"type": "http", "url": "http://mcp.example/mcp"}
            }
        })
        .to_string(),
    )
    .unwrap();

    let manifest = extensions::load(dir.path()).unwrap();

    let names: Vec<_> = manifest
        .mcp_servers
        .iter()
        .map(|server| server.name.as_str())
        .collect();
    assert_eq!(names, ["good"]);
    assert_eq!(manifest.skills.len(), 1);
    for skipped in ["query", "variable", "plain"] {
        assert!(
            manifest
                .diagnostics
                .iter()
                .any(|note| note.component == format!("mcpServers.{skipped}"))
        );
    }
}

#[test]
fn user_config_becomes_inputs_used_by_mcp_servers() {
    let dir = tempfile::tempdir().unwrap();
    create_agent_plugin(dir.path(), "tool", "1.0.0");
    std::fs::write(
        dir.path().join(".claude-plugin/plugin.json"),
        serde_json::json!({
            "name": "tool",
            "userConfig": {
                "project_id": {"type": "string", "title": "Project", "required": true},
                "api_key": {"type": "string", "sensitive": true}
            },
            "mcpServers": {
                "db": {
                    "command": "npx",
                    "env": {
                        "PROJECT": "${user_config.project_id}",
                        "KEY": "${user_config.api_key}",
                        "OTHER": "${user_config.undeclared}"
                    }
                }
            }
        })
        .to_string(),
    )
    .unwrap();

    let manifest = extensions::load(dir.path()).unwrap();

    let project = manifest.input("project_id").unwrap();
    assert_eq!(project.label, "Project");
    assert_eq!(project.kind, InputKind::String);
    assert!(project.required);
    let key = manifest.input("api_key").unwrap();
    assert_eq!(key.kind, InputKind::Secret);
    assert!(!key.required);
    let Transport::Stdio { env, .. } = &manifest.mcp_servers[0].transport else {
        panic!("expected a stdio server");
    };
    assert_eq!(env["PROJECT"], "{input:project_id}");
    assert_eq!(env["KEY"], "{input:api_key}");
    assert_eq!(env["OTHER"], "${user_config.undeclared}");
}

#[test]
fn commands_are_loaded_as_skills() {
    let dir = tempfile::tempdir().unwrap();
    create_agent_plugin(dir.path(), "tool", "1.0.0");
    std::fs::write(
        dir.path().join(".claude-plugin/plugin.json"),
        serde_json::json!({"name": "tool"}).to_string(),
    )
    .unwrap();
    for name in ["review", "lint", "bad name"] {
        std::fs::write(
            dir.path().join(format!("commands/{name}.md")),
            "---\ndescription: Review the change\n---\nReview $ARGUMENTS\n",
        )
        .unwrap();
    }

    let manifest = extensions::load(dir.path()).unwrap();

    let skills: Vec<_> = manifest
        .skills
        .iter()
        .map(|skill| (skill.name.as_str(), skill.path.as_str()))
        .collect();
    assert_eq!(
        skills,
        [("lint", "skills/lint"), ("review", "commands/review.md")]
    );
    assert!(
        manifest
            .diagnostics
            .iter()
            .any(|note| note.component == "commands")
    );
}

#[test]
fn commands_beyond_the_skill_limit_are_left_out() {
    let dir = tempfile::tempdir().unwrap();
    create_agent_plugin(dir.path(), "tool", "1.0.0");
    std::fs::write(
        dir.path().join(".claude-plugin/plugin.json"),
        serde_json::json!({"name": "tool", "commands": ["./more", "one.md", "missing.md"]})
            .to_string(),
    )
    .unwrap();
    std::fs::create_dir_all(dir.path().join("more")).unwrap();
    std::fs::write(dir.path().join("one.md"), "One\n").unwrap();
    for index in 0..MAX_SKILLS {
        std::fs::write(dir.path().join(format!("more/c{index:03}.md")), "Go\n").unwrap();
    }

    let manifest = extensions::load(dir.path()).unwrap();

    assert_eq!(manifest.skills.len(), MAX_SKILLS);
    assert!(manifest.skills.iter().all(|skill| skill.name != "one"));
}
