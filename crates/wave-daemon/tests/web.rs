#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use tower::ServiceExt;

const SESSION: &str = "fixture-session-0123456789abcdefghijklmnop";
const COOKIE: &str = "waveos_session_4321=fixture-session-0123456789abcdefghijklmnop";

async fn app() -> (tempfile::TempDir, axum::Router) {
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
    (root, app)
}

#[tokio::test]
async fn custom_model_credentials_are_blocked_before_writes_and_redacted_on_reads() {
    const FIXTURE: &str = "fictional-waveos-web-auth";
    if std::env::var("WAVE_WEB_REDACTION_FIXTURE").is_err() {
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "custom_model_credentials_are_blocked_before_writes_and_redacted_on_reads",
                "--nocapture",
            ])
            .env("WAVE_WEB_REDACTION_FIXTURE", "1")
            .env("WAVE_FIXTURE_FAST_AUTH", FIXTURE)
            .env("WAVE_FIXTURE_TOKEN", "fictional-waveos")
            .env("WAVE_FIXTURE_AGENT_AUTH", "fictional-custom-agent-auth")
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
    let (root, app) = app().await;
    let mut config = wave_core::config::Config::load(root.path()).unwrap();
    config.models.fast.api_key_env = "WAVE_FIXTURE_FAST_AUTH".into();
    std::fs::write(
        root.path().join("waveos.toml"),
        toml::to_string(&config).unwrap(),
    )
    .unwrap();
    let store = wave_core::store::Store::open(root.path()).await.unwrap();
    store
        .put_document(
            "agents",
            "custom",
            &serde_json::json!({"model":{"api_key_env":"WAVE_FIXTURE_AGENT_AUTH"}}),
        )
        .await
        .unwrap();
    for (path, content) in [
        ("fixture.txt", FIXTURE),
        ("agent.txt", "fictional-custom-agent-auth"),
    ] {
        std::fs::write(root.path().join(path), content).unwrap();
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/file?path={path}"))
                    .header("host", "127.0.0.1:4321")
                    .header("cookie", COOKIE)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let data: serde_json::Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 2_000_000).await.unwrap())
                .unwrap();
        assert_eq!(data["content"], "[REDACTED]");
        assert_eq!(data["redacted"], true);
    }
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/file")
                .header("host", "127.0.0.1:4321")
                .header("cookie", COOKIE)
                .header("x-waveos-client", "web")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({"path":"safe.txt","content":FIXTURE}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert!(!root.path().join("safe.txt").exists());
    let mut task = wave_core::domain::Task::new("REDACTION".into(), "fixture".into(), 100, 100);
    task.prompt = FIXTURE.into();
    store.insert(&task).await.unwrap();
    store
        .record(&task.id, "agent_chunk", &FIXTURE)
        .await
        .unwrap();
    for uri in [
        "/api/snapshot".to_owned(),
        "/api/tasks/REDACTION".to_owned(),
        format!("/api/tasks/{FIXTURE}"),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(&uri)
                    .header("host", "127.0.0.1:4321")
                    .header("cookie", COOKIE)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let bytes = to_bytes(response.into_body(), 2_000_000).await.unwrap();
        let data: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let text = data.to_string();
        assert!(!text.contains(FIXTURE), "Credential in {uri}");
        assert!(text.contains("[REDACTED]"), "Missing redaction in {uri}");
        if uri == format!("/api/tasks/{FIXTURE}") {
            assert_eq!(data["error"], "Unknown task: [REDACTED]");
        }
    }
    std::fs::write(root.path().join("tracked.txt"), "initial").unwrap();
    for args in [
        vec!["add", "tracked.txt"],
        vec![
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "-m",
            "initial",
        ],
    ] {
        assert!(
            std::process::Command::new("git")
                .args(args)
                .current_dir(root.path())
                .output()
                .unwrap()
                .status
                .success()
        );
    }
    std::fs::write(root.path().join("tracked.txt"), FIXTURE).unwrap();
    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/diff")
                .header("host", "127.0.0.1:4321")
                .header("cookie", COOKIE)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let data: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 2_000_000).await.unwrap()).unwrap();
    assert!(!data["diff"].as_str().unwrap().contains(FIXTURE));
    assert!(data["diff"].as_str().unwrap().contains("[REDACTED]"));
}

#[tokio::test]
async fn serves_application_and_real_empty_snapshot() {
    let (_root, app) = app().await;
    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/snapshot")
                .header("host", "127.0.0.1:4321")
                .header("cookie", COOKIE)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let data: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 2_000_000).await.unwrap()).unwrap();
    assert_eq!(data["tasks"], serde_json::json!([]));
    assert_eq!(data["version"], "0.1.0");
}

#[tokio::test]
async fn rejects_cross_origin_mutations_and_dns_rebinding() {
    let (_root, app) = app().await;
    for (host, origin, client) in [
        ("evil.example:4321", "http://evil.example:4321", "web"),
        ("127.0.0.1:4321", "https://evil.example", "web"),
        ("127.0.0.1:4321", "http://127.0.0.1:4321", ""),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/tasks")
                    .header("host", host)
                    .header("cookie", COOKIE)
                    .header("origin", origin)
                    .header("x-waveos-client", client)
                    .header("content-type", "application/json")
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
}

#[tokio::test]
async fn creates_task_with_user_selected_verification() {
    let (root, app) = app().await;
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/tasks")
                .header("host", "127.0.0.1:4321")
                .header("cookie", COOKIE)
                .header("x-waveos-client", "web")
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"title":"Implementar soma","verify":["cargo","test"],"mode":"worktree"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let store = wave_core::store::Store::open(root.path()).await.unwrap();
    assert_eq!(store.list().await.unwrap()[0].verify, vec!["cargo", "test"]);
}

#[tokio::test]
async fn file_api_refuses_private_environment_files() {
    let (root, app) = app().await;
    std::fs::write(root.path().join(".env"), "fixture-value").unwrap();
    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/file?path=.env")
                .header("host", "127.0.0.1:4321")
                .header("cookie", COOKIE)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn diff_excludes_private_files_even_when_git_tracks_them() {
    let (root, app) = app().await;
    std::fs::write(root.path().join(".env"), "fixture-original").unwrap();
    std::fs::write(root.path().join("code.txt"), "before").unwrap();
    for args in [
        vec!["add", ".env", "code.txt"],
        vec![
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "-m",
            "initial",
        ],
    ] {
        assert!(
            std::process::Command::new("git")
                .args(args)
                .current_dir(root.path())
                .output()
                .unwrap()
                .status
                .success()
        );
    }
    std::fs::write(root.path().join(".env"), "fixture-private-change").unwrap();
    std::fs::write(root.path().join("code.txt"), "after").unwrap();
    std::fs::write(root.path().join("created.txt"), "brand-new-content").unwrap();
    std::fs::write(root.path().join(".env.local"), "fixture-private-new").unwrap();
    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/diff")
                .header("host", "127.0.0.1:4321")
                .header("cookie", COOKIE)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let bytes = to_bytes(response.into_body(), 2_000_000).await.unwrap();
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(text.contains("after"));
    assert!(!text.contains("fixture-private-change"));
    assert!(text.contains("brand-new-content"));
    assert!(!text.contains("fixture-private-new"));
}

#[tokio::test]
async fn task_archival_preserves_workspace_files_and_accounting() {
    let (root, app) = app().await;
    std::fs::write(root.path().join("preserved.txt"), "keep").unwrap();
    let store = wave_core::store::Store::open(root.path()).await.unwrap();
    let mut task = wave_core::domain::Task::new("TASK-DELETE".into(), "fixture".into(), 100, 100);
    task.state = wave_core::domain::State::Canceled;
    store.insert(&task).await.unwrap();
    let response = app
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/api/tasks/TASK-DELETE")
                .header("host", "127.0.0.1:4321")
                .header("cookie", COOKIE)
                .header("x-waveos-client", "web")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(store.get("TASK-DELETE").await.unwrap().archived);
    assert_eq!(
        std::fs::read_to_string(root.path().join("preserved.txt")).unwrap(),
        "keep"
    );
}

#[tokio::test]
async fn pausing_a_schedule_preserves_its_current_budget_and_run_count() {
    let (root, app) = app().await;
    let store = wave_core::store::Store::open(root.path()).await.unwrap();
    store.put_document("schedules","SCHEDULE",&serde_json::json!({"id":"SCHEDULE","title":"fixture","task_id":"TASK-1","interval_secs":60,"enabled":true,"max_runs":3,"remaining_micros":42,"runs":2,"next_run":0,"last_error":null})).await.unwrap();
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/schedules/SCHEDULE/toggle")
                .header("host", "127.0.0.1:4321")
                .header("cookie", COOKIE)
                .header("x-waveos-client", "web")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"enabled":false}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let value = store
        .document("schedules", "SCHEDULE")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(value["remaining_micros"], 42);
    assert_eq!(value["runs"], 2);
    assert_eq!(value["enabled"], false);
}

async fn call(
    app: &axum::Router,
    method: &str,
    uri: &str,
    body: Option<&str>,
) -> (StatusCode, serde_json::Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "127.0.0.1:4321")
        .header("cookie", COOKIE);
    if method != "GET" {
        builder = builder.header("x-waveos-client", "web");
    }
    let response = app
        .clone()
        .oneshot(
            builder
                .header("content-type", "application/json")
                .body(body.map_or_else(Body::empty, |text| Body::from(text.to_owned())))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 2_000_000).await.unwrap();
    let value = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
    (status, value)
}

#[tokio::test]
async fn profile_api_covers_the_full_lifecycle() {
    let (_root, app) = app().await;
    let (status, snapshot) = call(&app, "GET", "/api/snapshot", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(snapshot["active_profile"], "default");
    assert_eq!(snapshot["profiles"].as_array().unwrap().len(), 1);

    let (status, created) = call(
        &app,
        "POST",
        "/api/profiles",
        Some(r#"{"id":"work","name":"Work"}"#),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(created["id"], "work");
    let (status, _) = call(
        &app,
        "POST",
        "/api/profiles",
        Some(r#"{"id":"other","name":"work"}"#),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, renamed) = call(
        &app,
        "PUT",
        "/api/profiles/work",
        Some(r#"{"name":"Office"}"#),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(renamed["name"], "Office");

    let (status, activated) = call(&app, "POST", "/api/profiles/work/activate", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(activated["active"], true);
    let (_, snapshot) = call(&app, "GET", "/api/snapshot", None).await;
    assert_eq!(snapshot["active_profile"], "work");

    let (status, _) = call(&app, "DELETE", "/api/profiles/work", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    call(&app, "POST", "/api/profiles/default/activate", None).await;
    let (status, _) = call(&app, "DELETE", "/api/profiles/work", None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, list) = call(&app, "GET", "/api/profiles", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn profile_mutations_require_the_client_header() {
    let (_root, app) = app().await;
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/profiles")
                .header("host", "127.0.0.1:4321")
                .header("cookie", COOKIE)
                .header("content-type", "application/json")
                .body(Body::from(r#"{"id":"work","name":"Work"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn extension_and_marketplace_http_apis_work_end_to_end() {
    let (_root, app) = app().await;
    let ext_dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(ext_dir.path().join(".claude-plugin")).unwrap();
    std::fs::create_dir_all(ext_dir.path().join("skills/helper")).unwrap();
    std::fs::write(
        ext_dir.path().join("skills/helper/SKILL.md"),
        "# Helper\nHelpful skill.\n",
    )
    .unwrap();
    std::fs::write(
        ext_dir.path().join(".claude-plugin/plugin.json"),
        serde_json::json!({
            "name": "http-ext",
            "version": "1.0.0",
            "description": "HTTP API test extension",
            "mcpServers": {
                "local": {
                    "command": "echo",
                    "args": ["ok"]
                }
            }
        })
        .to_string(),
    )
    .unwrap();

    let catalog_dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(catalog_dir.path().join("v3")).unwrap();
    std::fs::write(
        catalog_dir.path().join("v3/extensions.json"),
        serde_json::json!({
            "manifest_version": 3,
            "entries": [
                {
                    "entry_id": "http-ext",
                    "name": "HTTP Ext",
                    "description": "Test catalog item",
                    "version": "1.0.0",
                    "tier": "official",
                    "artifact_url": ext_dir.path().to_string_lossy(),
                    "x-compozy": {"category": "tools", "featured": true}
                }
            ]
        })
        .to_string(),
    )
    .unwrap();

    let src_body = serde_json::json!({
        "name": "local-cat",
        "location": format!("file://{}", catalog_dir.path().display()),
        "kind": "custom",
        "enabled": true
    })
    .to_string();

    let (status, dry) = call(
        &app,
        "POST",
        "/api/marketplace/sources?dry_run=true",
        Some(&src_body),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(dry["entries"], 1);

    let (status, _) = call(&app, "POST", "/api/marketplace/sources", Some(&src_body)).await;
    assert_eq!(status, StatusCode::OK);

    let (status, sections) = call(&app, "GET", "/api/marketplace/sections", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(sections["sections"][0]["id"], "featured");

    let (status, entry) = call(
        &app,
        "GET",
        "/api/marketplace/entries/local-cat/http-ext",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let artifact = entry["payload"]["artifact_url"]
        .as_str()
        .unwrap()
        .to_owned();

    let (status, preview) = call(
        &app,
        "POST",
        "/api/extensions/preview-install",
        Some(&serde_json::json!({"source": artifact, "tier": "official"}).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let review_digest = preview["review_digest"].as_str().unwrap().to_owned();

    let (status, installed) = call(
        &app,
        "POST",
        "/api/extensions",
        Some(
            &serde_json::json!({
                "source": artifact,
                "tier": "official",
                "origin_source": "local-cat",
                "origin_entry": "http-ext",
                "confirm_review_digest": review_digest,
                "enabled": true
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(installed["extension"]["name"], "http-ext");

    let (status, list) = call(&app, "GET", "/api/extensions", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["enabled_for_active"], true);

    let (status, _) = call(
        &app,
        "PUT",
        "/api/extensions/http-ext/enablement",
        Some(r#"{"enabled":false}"#),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, removed) = call(&app, "DELETE", "/api/extensions/http-ext", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(removed["removed_package"], true);
}

#[tokio::test]
async fn oauth_status_and_invalid_callback_routes_work() {
    let (_dir, app) = app().await;

    let pkg = tempfile::tempdir().unwrap();
    std::fs::write(
        pkg.path().join("extension.toml"),
        r#"name = "oauth-ext"
version = "1.0.0"
description = "OAuth extension"

[[mcp_servers]]
name = "remote"
transport = "http"
url = "https://mcp.example.com/mcp"

[mcp_servers.auth]
method = "oauth"
registration = "dynamic"
"#,
    )
    .unwrap();

    let (status, _) = call(
        &app,
        "POST",
        "/api/extensions",
        Some(
            &serde_json::json!({
                "source": pkg.path().to_string_lossy(),
                "tier": "official",
                "origin_source": "local",
                "origin_entry": "oauth-ext",
                "enabled": true
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, oauth) = call(&app, "GET", "/api/extensions/oauth-ext/oauth/status", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(oauth.as_array().unwrap().len(), 1);
    assert_eq!(oauth[0]["server"], "remote");
    assert_eq!(oauth[0]["status"], "disconnected");

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/oauth/callback?state=invalid&code=abc")
                .header("host", "127.0.0.1:4321")
                .header("cookie", COOKIE)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = to_bytes(response.into_body(), 2_000_000).await.unwrap();
    let html = String::from_utf8_lossy(&body);
    assert!(html.contains("Sessão expirada"));

    let (status, _) = call(
        &app,
        "DELETE",
        "/api/extensions/oauth-ext/oauth/remote",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

async fn raw(app: &axum::Router, uri: &str, cookie: Option<&str>) -> axum::response::Response {
    let mut builder = Request::builder().uri(uri).header("host", "127.0.0.1:4321");
    if let Some(cookie) = cookie {
        builder = builder.header("cookie", cookie);
    }
    app.clone()
        .oneshot(builder.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

#[tokio::test]
async fn requests_without_a_valid_session_are_rejected() {
    let (_root, app) = app().await;
    for uri in ["/api/snapshot", "/api/files", "/", "/app.js"] {
        assert_eq!(
            raw(&app, uri, None).await.status(),
            StatusCode::UNAUTHORIZED,
            "{uri}"
        );
    }
    for cookie in [
        "waveos_session_4321=fixture-session-0123456789abcdefghijklmnoq",
        "waveos_session_4321=",
        "waveos_session_9999=fixture-session-0123456789abcdefghijklmnop",
        "other=fixture-session-0123456789abcdefghijklmnop",
    ] {
        assert_eq!(
            raw(&app, "/api/snapshot", Some(cookie)).await.status(),
            StatusCode::UNAUTHORIZED,
            "{cookie}"
        );
    }
    let response = raw(
        &app,
        "/api/snapshot",
        Some(&format!("theme=dark; {COOKIE}")),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn bootstrap_url_sets_an_http_only_session_cookie_and_leaves_the_url() {
    let (_root, app) = app().await;
    let rejected = raw(&app, "/?auth=fixture-session-wrong", None).await;
    assert_eq!(rejected.status(), StatusCode::UNAUTHORIZED);
    assert!(rejected.headers().get("set-cookie").is_none());
    let response = raw(&app, &format!("/?auth={SESSION}"), None).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(response.headers()["location"], "/");
    let cookie = response.headers()["set-cookie"]
        .to_str()
        .unwrap()
        .to_owned();
    assert!(cookie.starts_with(COOKIE), "{cookie}");
    for attribute in ["HttpOnly", "SameSite=Lax", "Path=/"] {
        assert!(cookie.contains(attribute), "{cookie}");
    }
    let pair = cookie.split(';').next().unwrap();
    let page = raw(&app, "/", Some(pair)).await;
    assert_eq!(page.status(), StatusCode::OK);
    let foreign = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/?auth={SESSION}"))
                .header("host", "evil.example:4321")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(foreign.status(), StatusCode::FORBIDDEN);
    assert!(foreign.headers().get("set-cookie").is_none());
}

#[tokio::test]
async fn credential_policy_is_loaded_only_for_error_responses_and_fails_closed() {
    let (root, app) = app().await;
    std::fs::write(root.path().join("waveos.toml"), "workspace = 'invalid'").unwrap();
    let (status, profiles) = call(&app, "GET", "/api/profiles", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(profiles.as_array().unwrap().len(), 1);
    let (status, failure) = call(&app, "GET", "/api/snapshot", None).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        failure["error"],
        "Não foi possível carregar a política de proteção de credenciais"
    );
}

#[tokio::test]
async fn file_api_checks_resolved_targets_and_refuses_writes_through_symlinks() {
    let (root, app) = app().await;
    let path = root.path();
    std::fs::write(path.join(".env"), "fixture-private").unwrap();
    std::fs::create_dir_all(path.join(".git/hooks")).unwrap();
    std::fs::write(path.join(".git/hooks/pre-commit"), "#!/bin/sh\n").unwrap();
    std::fs::write(path.join("plain.txt"), "before").unwrap();
    std::os::unix::fs::symlink(".env", path.join("notes.txt")).unwrap();
    std::os::unix::fs::symlink(".git/hooks/pre-commit", path.join("hook.sh")).unwrap();
    std::os::unix::fs::symlink(".git", path.join("meta")).unwrap();
    std::os::unix::fs::symlink("plain.txt", path.join("alias.txt")).unwrap();
    for (relative, content) in [
        (".npmrc", "registry"),
        ("server.pem", "pem"),
        ("deploy.key", "key"),
        (".aws/credentials", "aws"),
        (".ssh/config", "ssh"),
        (".netrc", "netrc"),
        (".pypirc", "pypi"),
    ] {
        let file = path.join(relative);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, content).unwrap();
    }
    for relative in [
        "notes.txt",
        "hook.sh",
        "meta/hooks/pre-commit",
        ".npmrc",
        "server.pem",
        "deploy.key",
        ".aws/credentials",
        ".ssh/config",
        ".netrc",
        ".pypirc",
    ] {
        let (status, _) = call(&app, "GET", &format!("/api/file?path={relative}"), None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "read {relative}");
    }
    let (status, alias) = call(&app, "GET", "/api/file?path=alias.txt", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(alias["content"], "before");
    for relative in ["notes.txt", "hook.sh", "alias.txt", "meta/hooks/pre-commit"] {
        let body = serde_json::json!({"path":relative,"content":"echo owned"}).to_string();
        let (status, _) = call(&app, "PUT", "/api/file", Some(&body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "write {relative}");
    }
    assert_eq!(
        std::fs::read_to_string(path.join(".env")).unwrap(),
        "fixture-private"
    );
    assert_eq!(
        std::fs::read_to_string(path.join(".git/hooks/pre-commit")).unwrap(),
        "#!/bin/sh\n"
    );
    assert_eq!(
        std::fs::read_to_string(path.join("plain.txt")).unwrap(),
        "before"
    );
    let (status, _) = call(
        &app,
        "PUT",
        "/api/file",
        Some(r#"{"path":"plain.txt","content":"after"}"#),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        std::fs::read_to_string(path.join("plain.txt")).unwrap(),
        "after"
    );
    let (_, listing) = call(&app, "GET", "/api/files", None).await;
    let files: Vec<&str> = listing["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| file.as_str().unwrap())
        .collect();
    for hidden in [".npmrc", "server.pem", "deploy.key", ".netrc", ".pypirc"] {
        assert!(!files.contains(&hidden), "{hidden} listed");
    }
}

#[tokio::test]
async fn api_errors_use_status_codes_that_match_their_cause() {
    let (_root, app) = app().await;
    let (status, body) = call(&app, "GET", "/api/tasks/TASK-MISSING", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let (status, body) = call(
        &app,
        "PUT",
        "/api/profiles/missing",
        Some(r#"{"name":"Ghost"}"#),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let (status, body) = call(&app, "GET", "/api/file?path=missing.txt", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let (status, body) = call(&app, "GET", "/api/file?path=../escape.txt", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}

async fn get_json(app: &axum::Router, uri: &str) -> (StatusCode, serde_json::Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(uri)
                .header("host", "127.0.0.1:4321")
                .header("cookie", COOKIE)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 2_000_000).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

#[tokio::test]
async fn run_history_and_turn_pages_are_readable() {
    use wave_core::{
        runs::{RunOutcome, RunService},
        sessions::{SessionService, TurnInput},
    };
    let (root, app) = app().await;
    let store = wave_core::store::Store::open(root.path()).await.unwrap();
    store
        .insert(&wave_core::domain::Task::new(
            "TASK-1".into(),
            "fixture".into(),
            100,
            100,
        ))
        .await
        .unwrap();
    let runs = RunService::new(store.clone());
    let sessions = SessionService::new(store.clone());
    let first = runs.start("TASK-1", "request-1").await.unwrap();
    let session = sessions.ensure(&first.id).await.unwrap();
    for text in ["one", "two", "three"] {
        let turn = sessions
            .prompt(&session.id, TurnInput::new(text))
            .await
            .unwrap();
        sessions.complete(&turn.id, None).await.unwrap();
    }
    runs.finish(&first.id, RunOutcome::Failed).await.unwrap();
    runs.start("TASK-1", "request-2").await.unwrap();
    let (status, history) = get_json(&app, "/api/tasks/TASK-1/runs").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(history["runs"].as_array().unwrap().len(), 2);
    assert_eq!(history["runs"][0]["run"]["outcome"], "failed");
    assert_eq!(history["runs"][0]["session"]["id"], session.id.as_str());
    assert!(history["runs"][1]["session"].is_null());
    let (_, page) = get_json(&app, &format!("/api/sessions/{}/turns?limit=2", session.id)).await;
    assert_eq!(page["turns"][0]["input"], "one");
    assert_eq!(page["next"], 2);
    let (_, rest) = get_json(
        &app,
        &format!("/api/sessions/{}/turns?after=2&limit=2", session.id),
    )
    .await;
    assert_eq!(rest["turns"][0]["input"], "three");
    assert!(rest["next"].is_null());
    let (missing, _) = get_json(&app, "/api/tasks/UNKNOWN/runs").await;
    assert_eq!(missing, StatusCode::NOT_FOUND);
}

async fn send_json(
    app: &axum::Router,
    method: &str,
    uri: &str,
    body: serde_json::Value,
) -> (StatusCode, serde_json::Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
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

#[tokio::test]
async fn agent_routes_resolve_the_same_definition_as_the_core() {
    let (root, app) = app().await;
    let body = serde_json::json!({"id":"builder","name":"Builder","tier":"deep","model":{"command":["agent"]},"instructions":"Keep it small"});
    let (status, _) = send_json(&app, "PUT", "/api/agents/builder", body.clone()).await;
    assert_eq!(status, StatusCode::OK);
    let (_, snapshot) = get_json(&app, "/api/snapshot").await;
    assert_eq!(snapshot["agents"][0]["revision"], 1);
    let mut stale = snapshot["agents"][0].clone();
    stale["name"] = "Renamed".into();
    let (status, _) = send_json(&app, "PUT", "/api/agents/builder", stale.clone()).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send_json(&app, "PUT", "/api/agents/builder", stale).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (_, detail) = get_json(&app, "/api/agents/builder").await;
    let store = wave_core::store::Store::open(root.path()).await.unwrap();
    let config = wave_core::config::Config::load(root.path()).unwrap();
    let resolved = wave_core::agents::AgentService::new(store)
        .resolve("default", "builder", &config)
        .await
        .unwrap();
    assert_eq!(detail["resolved"], serde_json::to_value(resolved).unwrap());
    assert_eq!(detail["history"].as_array().unwrap().len(), 2);
    let (status, _) = send_json(&app, "DELETE", "/api/agents/builder", serde_json::json!({})).await;
    assert_eq!(status, StatusCode::OK);
    let (_, snapshot) = get_json(&app, "/api/snapshot").await;
    assert!(snapshot["agents"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn loop_routes_publish_start_review_and_decide_once() {
    let (root, app) = app().await;
    let script = root.path().join(".waveos/agent.py");
    std::fs::write(
        &script,
        "import sys,json,pathlib
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if m=='initialize':v={'protocolVersion':1}
 elif m=='session/new':v={'sessionId':'s1'}
 elif m=='session/prompt':
  pathlib.Path('result.txt').write_text('done')
  v={'stopReason':'end_turn'}
 else:v={}
 if 'id' in r:print(json.dumps({'jsonrpc':'2.0','id':r['id'],'result':v}),flush=True)
",
    )
    .unwrap();
    let mut config = wave_core::config::Config::load(root.path()).unwrap();
    config.policy.strict_budget = false;
    config.models.deep.command = vec!["python3".into(), script.to_string_lossy().into_owned()];
    std::fs::write(
        root.path().join("waveos.toml"),
        toml::to_string(&config).unwrap(),
    )
    .unwrap();
    for args in [
        vec!["add", "-A"],
        vec![
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "-qm",
            "initial",
        ],
    ] {
        assert!(
            std::process::Command::new("git")
                .args(args)
                .current_dir(root.path())
                .output()
                .unwrap()
                .status
                .success()
        );
    }
    let invalid = serde_json::json!({"id":"ship","name":"Ship","prompt":"create result.txt","verify":[],"cost_ceiling_micros":1000,"token_budget":1000});
    let (status, _) = send_json(&app, "POST", "/api/loops", invalid.clone()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let mut valid = invalid;
    valid["verify"] = serde_json::json!(["test", "-f", "result.txt"]);
    let (status, published) = send_json(&app, "POST", "/api/loops", valid).await;
    assert_eq!(status, StatusCode::OK, "{published}");
    let (status, run) = send_json(
        &app,
        "POST",
        "/api/loops/ship/start",
        serde_json::json!({"request_id":"request-1"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{run}");
    let path = format!("/api/loop-runs/{}", run["id"].as_str().unwrap());
    let detail = tokio::time::timeout(std::time::Duration::from_secs(30), async {
        loop {
            let (_, detail) = get_json(&app, &path).await;
            if detail["run"]["status"] != "running" {
                break detail;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(detail["run"]["status"], "waiting", "{detail}");
    assert_eq!(detail["run"]["iteration"], 1);
    assert_eq!(detail["balance"]["available"]["tokens"], 1000);
    assert_eq!(detail["steps"][1]["kind"], "verify");
    let decision =
        serde_json::json!({"revision":detail["run"]["revision"],"action":"approve","findings":""});
    let (status, done) = send_json(&app, "POST", &format!("{path}/decide"), decision.clone()).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(done["outcome"], "done");
    let (status, _) = send_json(&app, "POST", &format!("{path}/decide"), decision).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (_, listing) = get_json(&app, "/api/loops").await;
    assert_eq!(listing["definitions"][0]["id"], "ship");
    assert_eq!(listing["runs"][0]["outcome"], "done");
}

#[tokio::test]
async fn legacy_agent_payloads_keep_fields_they_do_not_send() {
    let (_root, app) = app().await;
    let full = serde_json::json!({"id":"builder","name":"Builder","tier":"deep","model":{"command":["agent"]},"instructions":"Keep it small","limits":{"max_attempts":1,"timeout_secs":null}});
    let (status, _) = send_json(&app, "PUT", "/api/agents/builder", full).await;
    assert_eq!(status, StatusCode::OK);
    let legacy = serde_json::json!({"id":"builder","name":"Renamed","description":"","tier":"deep","model":{"command":["agent"]}});
    let (status, _) = send_json(&app, "PUT", "/api/agents/builder", legacy).await;
    assert_eq!(status, StatusCode::OK);
    let (_, detail) = get_json(&app, "/api/agents/builder").await;
    assert_eq!(detail["current"]["name"], "Renamed");
    assert_eq!(detail["current"]["instructions"], "Keep it small");
    assert_eq!(detail["current"]["limits"]["max_attempts"], 1);
}

#[tokio::test]
async fn connection_routes_are_validated_and_oauth_state_must_match() {
    let (_root, app) = app().await;
    let (status, listing) = get_json(&app, "/api/connections").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listing["connections"], serde_json::json!([]));
    let (status, _) = send_json(
        &app,
        "POST",
        "/api/connections",
        serde_json::json!({"id":"work","extension":"missing","server":"api"}),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = get_json(&app, "/api/connections/work").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/oauth/callback?state=forged&code=fixture")
                .header("host", "127.0.0.1:4321")
                .header("cookie", COOKIE)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn signed_webhooks_bypass_the_session_but_not_the_signature() {
    let (root, app) = app().await;
    let store = wave_core::store::Store::open(root.path()).await.unwrap();
    let mut template = wave_core::domain::Task::new("TEMPLATE".into(), "fixture".into(), 100, 100);
    template.verify = vec!["true".into()];
    store.insert(&template).await.unwrap();
    store
        .put_document(
            "schedules",
            "hook",
            &serde_json::json!({"id":"hook","title":"fixture","task_id":"TEMPLATE","event":{"provider":"github","secret_env":"CARGO_PKG_NAME","events":["push"]},"interval_secs":60,"enabled":true,"max_runs":3,"remaining_micros":1000}),
        )
        .await
        .unwrap();
    let body = br#"{"ref":"main"}"#;
    let key = std::env::var("CARGO_PKG_NAME").unwrap();
    let signature: String = wave_core::security::hmac_sha256(key.as_bytes(), body)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let deliver = |signature: String, host: &str, origin: bool, body: Vec<u8>| {
        let mut request = Request::builder()
            .method("POST")
            .uri("/api/hooks/github/hook")
            .header("host", host)
            .header("x-github-delivery", "delivery-1")
            .header("x-github-event", "push")
            .header("x-hub-signature-256", format!("sha256={signature}"));
        if origin {
            request = request.header("origin", "http://127.0.0.1:4321");
        }
        app.clone().oneshot(request.body(Body::from(body)).unwrap())
    };
    let host = "127.0.0.1:4321";
    let status = deliver("00".into(), host, false, body.to_vec())
        .await
        .unwrap()
        .status();
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let status = deliver(signature.clone(), "example.test", false, body.to_vec())
        .await
        .unwrap()
        .status();
    assert_eq!(status, StatusCode::FORBIDDEN);
    let status = deliver(signature.clone(), host, true, body.to_vec())
        .await
        .unwrap()
        .status();
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let status = deliver(signature.clone(), host, false, vec![0; 1_048_577])
        .await
        .unwrap()
        .status();
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    for _ in 0..2 {
        let status = deliver(signature.clone(), host, false, body.to_vec())
            .await
            .unwrap()
            .status();
        assert_eq!(status, StatusCode::ACCEPTED);
    }
    let automations =
        wave_core::automations::AutomationService::new(root.path().to_owned(), store.clone());
    assert_eq!(automations.firings("hook").await.unwrap().len(), 1);
}

#[tokio::test]
async fn delegation_and_handoff_routes_use_the_core_contracts() {
    let (root, app) = app().await;
    let store = wave_core::store::Store::open(root.path()).await.unwrap();
    let mut parent = wave_core::domain::Task::new("PARENT".into(), "parent".into(), 100, 100);
    parent.verify = vec!["true".into()];
    store.insert(&parent).await.unwrap();
    let run = wave_core::runs::RunService::new(store.clone())
        .start("PARENT", "first")
        .await
        .unwrap();
    let uri = format!("/api/runs/{}/children", run.id);
    let body = r#"{"request_id":"a","title":"part","prompt":"do it","verify":["true"],"cost_micros":10,"tokens":10}"#;
    let (status, child) = call(&app, "POST", &uri, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{child}");
    let (status, summary) = call(&app, "GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(summary["pending"], 1);
    let (status, summary) = call(&app, "POST", &format!("{uri}/cancel"), None).await;
    assert_eq!(status, StatusCode::OK, "{summary}");
    assert_eq!(summary["pending"], 0);
    let (status, _) = call(&app, "POST", "/api/handoffs/0000/confirm", None).await;
    assert_ne!(status, StatusCode::OK);
}

#[tokio::test]
async fn memory_and_instance_routes_keep_provenance_and_pause() {
    let (_root, app) = app().await;
    let body = r#"{"id":"style","content":"small steps","selected":true,"expected_revision":null}"#;
    let (status, note) = call(&app, "PUT", "/api/memory", Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{note}");
    assert_eq!(note["author"], "web");
    let (status, _) = call(&app, "PUT", "/api/memory", Some(body)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, _) = call(&app, "DELETE", "/api/memory/style?revision=1", None).await;
    assert_eq!(status, StatusCode::OK);
    let (_, notes) = call(&app, "GET", "/api/memory", None).await;
    assert_eq!(notes, serde_json::json!([]));
    let (status, instances) = call(&app, "GET", "/api/instances", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(instances, serde_json::json!([]));
    let (status, _) = call(&app, "POST", "/api/instances/none/check", None).await;
    assert_ne!(status, StatusCode::OK);
}

#[tokio::test]
async fn overview_and_event_pages_share_ids_and_redact_details() {
    let (root, app) = app().await;
    let store = wave_core::store::Store::open(root.path()).await.unwrap();
    let secret = std::env::var("CARGO_PKG_NAME").unwrap();
    store
        .put_document(
            "agents",
            "custom",
            &serde_json::json!({"model":{"api_key_env":"CARGO_PKG_NAME"}}),
        )
        .await
        .unwrap();
    let task = wave_core::domain::Task::new("TASK-1".into(), "fixture".into(), 100, 100);
    store.insert(&task).await.unwrap();
    let runs = wave_core::runs::RunService::new(store.clone());
    let run = runs.start("TASK-1", "first").await.unwrap();
    store
        .transition(
            "TASK-1",
            wave_core::domain::State::Slicing,
            Some(format!("stopped near {secret}")),
        )
        .await
        .unwrap();
    let (status, overview) = call(&app, "GET", "/api/overview", None).await;
    assert_eq!(status, StatusCode::OK, "{overview}");
    assert_eq!(overview["runs"][0]["id"], run.id.as_str());
    assert!(!overview.to_string().contains(&secret), "{overview}");
    let (status, page) = call(&app, "GET", "/api/domain-events?after=0&limit=900", None).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(page["cursor"], overview["cursor"]);
    assert!(
        page["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["entity"]["id"] == run.id.as_str())
    );
    let (_, stale) = call(&app, "GET", "/api/domain-events?after=999", None).await;
    assert_eq!(stale["resync_required"], true);
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/domain-events/stream")
                .header("host", "127.0.0.1:4321")
                .header("cookie", COOKIE)
                .header("last-event-id", "999")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 4096)
        .await
        .unwrap();
    assert!(String::from_utf8_lossy(&body).contains("resync_required"));
}

#[tokio::test]
async fn embedded_fonts_are_served_to_the_session_only() {
    let (_root, app) = app().await;
    for uri in [
        "/fonts/schibsted-grotesk.woff2",
        "/fonts/spline-sans-mono.woff2",
    ] {
        assert_eq!(
            raw(&app, uri, None).await.status(),
            StatusCode::UNAUTHORIZED,
            "{uri}"
        );
        let response = raw(&app, uri, Some(COOKIE)).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        assert_eq!(response.headers()["content-type"], "font/woff2", "{uri}");
        let body = to_bytes(response.into_body(), 2_000_000).await.unwrap();
        assert!(body.starts_with(b"wOF2"), "{uri}");
    }
    assert_eq!(
        raw(&app, "/fonts/unknown.woff2", Some(COOKIE))
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn activity_is_grouped_by_task_and_needs_a_start() {
    let (root, app) = app().await;
    let store = wave_core::store::Store::open(root.path()).await.unwrap();
    store
        .insert(&wave_core::domain::Task::new(
            "TASK-1".into(),
            "test".into(),
            100,
            100,
        ))
        .await
        .unwrap();
    store
        .record("TASK-1", "tool_activity", &"editing")
        .await
        .unwrap();
    let response = raw(
        &app,
        "/api/activity?since=2000-01-01T00:00:00Z",
        Some(COOKIE),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), 2_000_000).await.unwrap();
    let data: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(data["tasks"]["TASK-1"][0]["kind"], "tool_activity");
    assert_eq!(
        raw(&app, "/api/activity", Some(COOKIE)).await.status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        raw(&app, "/api/activity?since=2000-01-01T00:00:00Z", None)
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn daily_spend_needs_a_session_and_a_start() {
    let (_root, app) = app().await;
    let response = raw(&app, "/api/spend?since=2000-01-01T00:00:00Z", Some(COOKIE)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), 2_000_000).await.unwrap();
    let data: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(data["days"], serde_json::json!([]));
    assert_eq!(
        raw(&app, "/api/spend", Some(COOKIE)).await.status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        raw(&app, "/api/spend?since=2000-01-01T00:00:00Z", None)
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn lists_who_delegated_each_task() {
    let (root, app) = app().await;
    let store = wave_core::store::Store::open(root.path()).await.unwrap();
    let mut parent = wave_core::domain::Task::new("PARENT".into(), "parent".into(), 1000, 1000);
    parent.verify = vec!["true".into()];
    store.insert(&parent).await.unwrap();
    let run = wave_core::runs::RunService::new(store.clone())
        .start("PARENT", "first")
        .await
        .unwrap();
    let child = wave_core::delegation::DelegationService::new(root.path().to_owned(), store)
        .spawn(
            &run.id,
            wave_core::delegation::ChildRequest {
                request_id: "a".into(),
                title: "child".into(),
                prompt: "do the part".into(),
                verify: vec!["true".into()],
                agent: None,
                mode: None,
                cost_micros: 100,
                tokens: 100,
            },
        )
        .await
        .unwrap();
    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/delegations")
                .header("host", "127.0.0.1:4321")
                .header("cookie", COOKIE)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let data: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 2_000_000).await.unwrap()).unwrap();
    assert_eq!(
        data,
        serde_json::json!([{"parent_task_id": "PARENT", "child_task_id": child.task_id}])
    );
}

#[tokio::test]
async fn removing_a_loop_task_worktree_uses_its_run_workspace() {
    let (root, app) = app().await;
    let identity = [
        "-c",
        "user.name=Fixture",
        "-c",
        "user.email=fixture@example.invalid",
    ];
    assert!(
        std::process::Command::new("git")
            .args(identity)
            .args(["commit", "--allow-empty", "--quiet", "-m", "initial"])
            .current_dir(root.path())
            .status()
            .unwrap()
            .success()
    );
    let workspace = wave_core::workspace::Workspace::acquire(
        root.path(),
        "LOOP-RUN-1",
        wave_core::domain::WorkspaceMode::Worktree,
    )
    .await
    .unwrap();
    let path = workspace.path.clone();
    drop(workspace);
    let store = wave_core::store::Store::open(root.path()).await.unwrap();
    let mut task = wave_core::domain::Task::new("LOOP-TASK".into(), "fixture".into(), 100, 100);
    task.mode = Some(wave_core::domain::WorkspaceMode::Worktree);
    task.workspace_key = Some("LOOP-RUN-1".into());
    task.workspace = Some(path.display().to_string());
    store.insert(&task).await.unwrap();
    let response = app
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/api/worktrees/LOOP-TASK")
                .header("host", "127.0.0.1:4321")
                .header("cookie", COOKIE)
                .header("x-waveos-client", "web")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(!path.exists());
}

fn rerun_in_temp_home(test: &str) -> bool {
    if std::env::var_os("WAVE_ME_FIXTURE").is_some() {
        return false;
    }
    let home = tempfile::tempdir().unwrap();
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, "--nocapture"])
        .env("WAVE_ME_FIXTURE", "1")
        .env("HOME", home.path())
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed"));
    true
}

#[tokio::test]
async fn me_starts_empty_and_saves() {
    if rerun_in_temp_home("me_starts_empty_and_saves") {
        return;
    }
    let (_root, app) = app().await;
    let (status, data) = call(&app, "GET", "/api/me", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(data, serde_json::json!({ "me": null }));
    let (status, saved) = call(
        &app,
        "PUT",
        "/api/me",
        Some(r#"{"name":"Ana","email":"ana@example.com","accent":"teal"}"#),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["me"]["name"], "Ana");
    assert!(saved["me"]["joined_at"].as_i64().unwrap() > 0);
    let (_, data) = call(&app, "GET", "/api/me", None).await;
    assert_eq!(data, saved);
    let home = std::path::PathBuf::from(std::env::var_os("HOME").unwrap());
    assert!(home.join(".waveos/me.json").exists());
}

#[tokio::test]
async fn me_rejects_invalid_input() {
    if rerun_in_temp_home("me_rejects_invalid_input") {
        return;
    }
    let (_root, app) = app().await;
    for body in [
        r#"{"name":" ","accent":"teal"}"#,
        r#"{"name":"Ana","accent":"purple"}"#,
        r#"{"name":"Ana","accent":"teal","admin":true}"#,
    ] {
        let (status, data) = call(&app, "PUT", "/api/me", Some(body)).await;
        assert!(status.is_client_error(), "{body} {status} {data}");
    }
    let (status, data) = call(
        &app,
        "PUT",
        "/api/me",
        Some(r#"{"name":" ","accent":"teal"}"#),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(data["error"].as_str().unwrap().contains("nome"));
    let (_, data) = call(&app, "GET", "/api/me", None).await;
    assert_eq!(data["me"], serde_json::Value::Null);
}

#[tokio::test]
async fn me_routes_require_the_session() {
    if rerun_in_temp_home("me_routes_require_the_session") {
        return;
    }
    let (_root, app) = app().await;
    for uri in ["/api/me", "/api/me/suggestion"] {
        assert_eq!(
            raw(&app, uri, None).await.status(),
            StatusCode::UNAUTHORIZED
        );
    }
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/me")
                .header("host", "127.0.0.1:4321")
                .header("x-waveos-client", "web")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"name":"Ana","accent":"teal"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let home = std::path::PathBuf::from(std::env::var_os("HOME").unwrap());
    assert!(!home.join(".waveos/me.json").exists());
}

#[tokio::test]
async fn suggestion_reads_git_identity() {
    if rerun_in_temp_home("suggestion_reads_git_identity") {
        return;
    }
    let (root, app) = app().await;
    for (key, value) in [
        ("user.name", "Ana Souza"),
        ("user.email", "ana@example.com"),
    ] {
        std::process::Command::new("git")
            .args(["config", key, value])
            .current_dir(root.path())
            .output()
            .unwrap();
    }
    let (status, data) = call(&app, "GET", "/api/me/suggestion", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        data,
        serde_json::json!({ "name": "Ana Souza", "email": "ana@example.com" })
    );
}

#[tokio::test]
async fn suggestion_is_empty_without_git_identity() {
    if rerun_in_temp_home("suggestion_is_empty_without_git_identity") {
        return;
    }
    let (_root, app) = app().await;
    let (status, data) = call(&app, "GET", "/api/me/suggestion", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(data, serde_json::json!({ "name": "", "email": "" }));
}

#[tokio::test]
async fn me_reports_disk_failures_in_portuguese() {
    if rerun_in_temp_home("me_reports_disk_failures_in_portuguese") {
        return;
    }
    let (_root, app) = app().await;
    let home = std::path::PathBuf::from(std::env::var_os("HOME").unwrap());
    std::fs::create_dir_all(home.join(".waveos/me.json/blocked")).unwrap();
    let (status, data) = call(
        &app,
        "PUT",
        "/api/me",
        Some(r#"{"name":"Ana","accent":"teal"}"#),
    )
    .await;
    assert!(status.is_server_error(), "{status} {data}");
    assert!(
        data["error"]
            .as_str()
            .unwrap()
            .starts_with("Não foi possível salvar o perfil"),
        "{data}"
    );
}

async fn needs_you_task(
    app: &axum::Router,
    root: &std::path::Path,
    permission: Option<&str>,
) -> wave_core::store::Store {
    let (status, _) = send_json(
        app,
        "POST",
        "/api/tasks",
        serde_json::json!({"title":"Aprovar","verify":["true"],"mode":"branch"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let store = wave_core::store::Store::open(root).await.unwrap();
    let id = store.list().await.unwrap()[0].id.clone();
    let mut task = store.get(&id).await.unwrap();
    task.permission_pending = permission.map(str::to_owned);
    store.save(&task).await.unwrap();
    store
        .transition(
            &id,
            wave_core::domain::State::NeedsYou,
            Some("Permissão".into()),
        )
        .await
        .unwrap();
    store
}

async fn started_running(store: &wave_core::store::Store, id: &str) -> bool {
    for _ in 0..50 {
        let events = store.events(id).await.unwrap();
        let failed = events.iter().any(|e| e["kind"] == "execution_error");
        let moved = store.get(id).await.unwrap().state != wave_core::domain::State::Planned;
        if failed || moved {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    false
}

#[tokio::test]
async fn approving_a_pending_permission_resumes_the_task_without_a_manual_run() {
    let (root, app) = app().await;
    let store = needs_you_task(&app, root.path(), Some("hash-1")).await;
    let id = store.list().await.unwrap()[0].id.clone();
    let (status, body) = send_json(
        &app,
        "POST",
        &format!("/api/tasks/{id}/approve"),
        serde_json::json!({"permission":"hash-1"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["ok"], true);
    assert!(body["start_error"].is_null(), "{body}");
    assert!(started_running(&store, &id).await, "a execução não iniciou");
    let task = store.get(&id).await.unwrap();
    assert_eq!(task.permission_pending, None);
    assert_eq!(task.approved_tools, vec!["hash-1".to_string()]);
    let events = store.events(&id).await.unwrap();
    assert!(events.iter().any(|e| e["kind"] == "approval"));
}

#[tokio::test]
async fn approving_extra_budget_without_a_permission_also_resumes_the_task() {
    let (root, app) = app().await;
    let store = needs_you_task(&app, root.path(), None).await;
    let id = store.list().await.unwrap()[0].id.clone();
    let before = store.get(&id).await.unwrap().cost_ceiling_micros;
    let (status, body) = send_json(
        &app,
        "POST",
        &format!("/api/tasks/{id}/approve"),
        serde_json::json!({"extra_micros":500_000,"extra_tokens":1000}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["start_error"].is_null(), "{body}");
    assert!(started_running(&store, &id).await, "a execução não iniciou");
    assert_eq!(
        store.get(&id).await.unwrap().cost_ceiling_micros,
        before + 500_000
    );
}

#[tokio::test]
async fn approving_the_wrong_permission_hash_neither_resumes_nor_clears_the_request() {
    let (root, app) = app().await;
    let store = needs_you_task(&app, root.path(), Some("hash-1")).await;
    let id = store.list().await.unwrap()[0].id.clone();
    let (status, body) = send_json(
        &app,
        "POST",
        &format!("/api/tasks/{id}/approve"),
        serde_json::json!({"permission":"outro-hash"}),
    )
    .await;
    assert!(!status.is_success(), "{status} {body}");
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let task = store.get(&id).await.unwrap();
    assert_eq!(task.state, wave_core::domain::State::NeedsYou);
    assert_eq!(task.permission_pending.as_deref(), Some("hash-1"));
    assert!(task.approved_tools.is_empty());
    let events = store.events(&id).await.unwrap();
    assert!(
        !events
            .iter()
            .any(|e| e["kind"] == "approval" || e["kind"] == "execution_error")
    );
}

#[tokio::test]
async fn approving_a_task_that_is_not_waiting_for_you_does_not_start_it() {
    let (root, app) = app().await;
    let (status, _) = send_json(
        &app,
        "POST",
        "/api/tasks",
        serde_json::json!({"title":"Planejada","verify":["true"],"mode":"branch"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let store = wave_core::store::Store::open(root.path()).await.unwrap();
    let id = store.list().await.unwrap()[0].id.clone();
    let (status, body) = send_json(
        &app,
        "POST",
        &format!("/api/tasks/{id}/approve"),
        serde_json::json!({}),
    )
    .await;
    assert!(!status.is_success(), "{status} {body}");
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(
        store.get(&id).await.unwrap().state,
        wave_core::domain::State::Planned
    );
    let events = store.events(&id).await.unwrap();
    assert!(!events.iter().any(|e| e["kind"] == "execution_error"));
}
