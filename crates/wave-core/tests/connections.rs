#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use std::{
    collections::BTreeMap,
    io::{Read, Write},
    path::Path,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::Duration,
};
use wave_core::{
    ErrorKind,
    agents::{AgentDefinition, AgentService},
    config::{Config, Trust},
    connections::{ConnectionBinding, ConnectionService, ConnectionState},
    domain::{State, Task},
    engine::Engine,
    extensions::{
        lifecycle::{InstallRequest, install},
        oauth,
        secrets::SecretStore,
        trust::Tier,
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
    dir
}

const MCP: &str = "import sys,json,pathlib
pathlib.Path(sys.argv[1]).write_text('started')
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if m=='initialize':v={'protocolVersion':'2025-03-26','serverInfo':{'name':'fixture'},'capabilities':{}}
 elif m=='tools/list':v={'tools':[{'name':'list_issues','description':'read issues'}]}
 else:v={}
 if 'id' in r:print(json.dumps({'jsonrpc':'2.0','id':r['id'],'result':v}),flush=True)
";

async fn add(root: &Path, store: &Store, name: &str, manifest: &str, files: &[(&str, &str)]) {
    let package = tempfile::tempdir().unwrap();
    std::fs::write(package.path().join("extension.toml"), manifest).unwrap();
    for (file, content) in files {
        std::fs::write(package.path().join(file), content).unwrap();
    }
    install(
        root,
        store,
        &Trust::default(),
        &InstallRequest {
            source: package.path().to_string_lossy().into_owned(),
            tier: Tier::Official,
            origin_source: "local".into(),
            origin_entry: name.into(),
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
}

async fn add_local(root: &Path, store: &Store, marker: &Path) {
    let manifest = format!(
        "name = \"tracker\"\nversion = \"1.0.0\"\ndescription = \"Local MCP\"\n\n[[mcp_servers]]\nname = \"api\"\ntransport = \"stdio\"\ncommand = [\"python3\", \"{{root}}/mcp.py\", \"{}\"]\n",
        marker.display()
    );
    add(root, store, "tracker", &manifest, &[("mcp.py", MCP)]).await;
}

async fn add_oauth(root: &Path, store: &Store) {
    add(
        root,
        store,
        "linear",
        "name = \"linear\"\nversion = \"1.0.0\"\ndescription = \"OAuth MCP\"\n\n[[mcp_servers]]\nname = \"api\"\ntransport = \"http\"\nurl = \"https://mcp.linear.app/mcp\"\n\n[mcp_servers.auth]\nmethod = \"oauth\"\nregistration = \"dynamic\"\n",
        &[],
    )
    .await;
}

fn binding(extension: &str, scopes: &[&str]) -> ConnectionBinding {
    ConnectionBinding {
        profile_id: "default".into(),
        id: "work".into(),
        extension: extension.into(),
        server: "api".into(),
        required_scopes: scopes.iter().map(|s| (*s).to_owned()).collect(),
    }
}

async fn put_token(secrets: &SecretStore, endpoint: &str, expires_in: i64, scopes: &[&str]) {
    let token = oauth::StoredToken {
        access_token: "fixture-access-before".into(),
        refresh_token: Some("fixture-refresh".into()),
        token_type: "Bearer".into(),
        expires_at: Some(oauth::now_secs() + expires_in),
        scopes: scopes.iter().map(|s| (*s).to_owned()).collect(),
        token_endpoint: endpoint.into(),
        client_id: "fixture-client".into(),
        client_secret: None,
        resource_url: "https://mcp.linear.app/mcp".into(),
    };
    secrets
        .set(
            &oauth::token_key("default", "linear", "api"),
            &serde_json::to_string(&token).unwrap(),
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn connection_scope_is_isolated_and_binding_never_starts_a_process() {
    let dir = repo();
    let store = Store::open(dir.path()).await.unwrap();
    let marker = dir.path().join("started");
    add_local(dir.path(), &store, &marker).await;
    store.create_profile("other", "Other").await.unwrap();
    let service = ConnectionService::new(store.clone(), SecretStore::memory());
    for broken in [
        binding("missing", &[]),
        ConnectionBinding {
            server: "missing".into(),
            ..binding("tracker", &[])
        },
        ConnectionBinding {
            profile_id: "other".into(),
            ..binding("tracker", &[])
        },
        ConnectionBinding {
            id: "../x".into(),
            ..binding("tracker", &[])
        },
        binding("tracker", &["read"]),
    ] {
        assert!(service.bind(broken).await.is_err());
    }
    service.bind(binding("tracker", &[])).await.unwrap();
    assert!(!marker.exists());
    assert_eq!(
        service.inspect("other", "work").await.unwrap_err().kind(),
        ErrorKind::NotFound
    );
    assert!(service.tools("other", "work").await.is_err());
    assert!(service.list("other").await.unwrap().is_empty());
    assert!(!marker.exists());
    let tools = service.tools("default", "work").await.unwrap();
    assert_eq!(tools[0].name, "list_issues");
    let status = service.inspect("default", "work").await.unwrap();
    assert_eq!(status.state, ConnectionState::Connected);
    service.disconnect("default", "work").await.unwrap();
    assert_eq!(
        service.inspect("default", "work").await.unwrap().state,
        ConnectionState::Disconnected
    );
    assert!(service.tools("default", "work").await.is_err());
}

fn token_endpoint(hits: Arc<AtomicUsize>) -> (String, mpsc::Receiver<()>, mpsc::Sender<()>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/token", listener.local_addr().unwrap());
    let (arrived, arrival) = mpsc::channel();
    let (release, released) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut buffer = [0_u8; 4096];
            let _ = stream.read(&mut buffer).unwrap();
            hits.fetch_add(1, Ordering::SeqCst);
            arrived.send(()).unwrap();
            released.recv().unwrap();
            let body = r#"{"access_token":"fixture-access-after","expires_in":3600}"#;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    (url, arrival, release)
}

#[tokio::test]
async fn refresh_is_serialized_and_disconnect_wins() {
    let dir = repo();
    let store = Store::open(dir.path()).await.unwrap();
    add_oauth(dir.path(), &store).await;
    let secrets = SecretStore::memory();
    let hits = Arc::new(AtomicUsize::new(0));
    let (url, arrival, release) = token_endpoint(hits.clone());
    put_token(&secrets, &url, 0, &["read"]).await;
    let refresh = |secrets: SecretStore| {
        tokio::spawn(async move {
            oauth::ensure_access_token("default", "linear", "api", &secrets).await
        })
    };
    let first = refresh(secrets.clone());
    let second = refresh(secrets.clone());
    tokio::task::spawn_blocking(move || arrival.recv_timeout(Duration::from_secs(5)))
        .await
        .unwrap()
        .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let service = ConnectionService::new(store.clone(), secrets.clone());
    service.bind(binding("linear", &["read"])).await.unwrap();
    let disconnect = tokio::spawn({
        let service = service.clone();
        async move { service.disconnect("default", "work").await }
    });
    tokio::time::sleep(Duration::from_millis(100)).await;
    release.send(()).unwrap();
    release.send(()).unwrap();
    disconnect.await.unwrap().unwrap();
    first.await.unwrap().unwrap();
    second.await.unwrap().unwrap();
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    assert!(
        oauth::load_token("default", "linear", "api", &secrets)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn scope_downgrade_and_expiry_are_diagnosed_without_tokens() {
    let dir = repo();
    let store = Store::open(dir.path()).await.unwrap();
    add_oauth(dir.path(), &store).await;
    let secrets = SecretStore::memory();
    let service = ConnectionService::new(store.clone(), secrets.clone());
    service.bind(binding("linear", &["read"])).await.unwrap();
    assert_eq!(
        service.inspect("default", "work").await.unwrap().state,
        ConnectionState::Disconnected
    );
    put_token(&secrets, "https://mcp.linear.app/token", 3600, &["profile"]).await;
    let downgraded = service.inspect("default", "work").await.unwrap();
    assert_eq!(downgraded.state, ConnectionState::Degraded);
    assert!(downgraded.guidance.contains("read"));
    assert!(service.usable("default", "work").await.is_err());
    let mut token = oauth::load_token("default", "linear", "api", &secrets)
        .await
        .unwrap()
        .unwrap();
    token.refresh_token = None;
    token.expires_at = Some(oauth::now_secs() - 10);
    token.scopes = vec!["read".into()];
    secrets
        .set(
            &oauth::token_key("default", "linear", "api"),
            &serde_json::to_string(&token).unwrap(),
        )
        .await
        .unwrap();
    let expired = service.inspect("default", "work").await.unwrap();
    assert_eq!(expired.state, ConnectionState::Expired);
    let text = serde_json::to_string(&expired).unwrap();
    assert!(!text.contains("fixture-access"), "{text}");
    assert!(!text.contains("fixture-refresh"), "{text}");
}

#[tokio::test]
async fn only_bound_agents_receive_a_connected_server() {
    let dir = repo();
    let store = Store::open(dir.path()).await.unwrap();
    let marker = dir.path().join(".waveos/mcp-started");
    add_local(dir.path(), &store, &marker).await;
    let service = ConnectionService::new(store.clone(), SecretStore::memory());
    service.bind(binding("tracker", &[])).await.unwrap();
    let fixture = tempfile::tempdir().unwrap();
    let seen = fixture.path().join("servers.txt");
    let script = fixture.path().join("agent.py");
    std::fs::write(
        &script,
        format!(
            "import sys,json
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if m=='initialize':v={{'protocolVersion':1}}
 elif m=='session/new':
  open({seen:?},'a').write(','.join(s['name'] for s in r['params']['mcpServers'])+';')
  v={{'sessionId':'s1'}}
 elif m=='session/prompt':
  import time;open('result.txt','w').write(str(time.time_ns()))
  v={{'stopReason':'end_turn'}}
 else:v={{}}
 if 'id' in r:print(json.dumps({{'jsonrpc':'2.0','id':r['id'],'result':v}}),flush=True)
"
        ),
    )
    .unwrap();
    let mut config = Config::default();
    config.policy.strict_budget = false;
    config.policy.require_red = false;
    config.models.deep.command = vec!["python3".into(), script.to_string_lossy().into_owned()];
    let agents = AgentService::new(store.clone());
    for (id, connections) in [("bound", vec!["work".to_owned()]), ("unbound", Vec::new())] {
        let mut definition = AgentDefinition::new(id, id, config.models.deep.clone());
        definition.connections = Some(connections);
        agents.publish("default", definition, None).await.unwrap();
    }
    let engine = Engine::new(dir.path().to_owned(), config, store.clone());
    for (task_id, agent) in [("TASK-1", "unbound"), ("TASK-2", "bound")] {
        let mut task = Task::new(task_id.into(), "implement".into(), 1000, 1000);
        task.verify = vec!["true".into()];
        task.agent = Some(agent.into());
        store.insert(&task).await.unwrap();
        engine.run(task_id).await.unwrap();
        assert_eq!(store.get(task_id).await.unwrap().state, State::Done);
    }
    assert_eq!(
        std::fs::read_to_string(&seen).unwrap(),
        "waveos;tracker-api,waveos;"
    );
    service.disconnect("default", "work").await.unwrap();
    let mut task = Task::new("TASK-3".into(), "implement".into(), 1000, 1000);
    task.verify = vec!["true".into()];
    task.agent = Some("bound".into());
    store.insert(&task).await.unwrap();
    assert!(
        engine.run("TASK-3").await.is_err()
            || store.get("TASK-3").await.unwrap().state != State::Done
    );
    assert_eq!(
        std::fs::read_to_string(&seen).unwrap(),
        "waveos;tracker-api,waveos;"
    );
}
