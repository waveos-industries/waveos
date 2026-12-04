#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use std::{
    io::Write,
    process::{Command, Stdio},
};

#[test]
fn stdio_daemon_serves_multiple_requests_and_shutdown() {
    let root = tempfile::tempdir().unwrap();
    Command::new("git")
        .args(["init", "--quiet"])
        .current_dir(root.path())
        .status()
        .unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime
        .block_on(wave_core::project::init(root.path()))
        .unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_wave-daemon"))
        .arg("--root")
        .arg(root.path())
        .arg("--stdio")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    input
        .write_all(b"{\"method\":\"ping\"}\n{\"method\":\"status\"}\n{\"method\":\"shutdown\"}\n")
        .unwrap();
    drop(input);
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let lines = String::from_utf8(output.stdout).unwrap();
    let responses: Vec<serde_json::Value> = lines
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(responses.len(), 3);
    assert_eq!(responses[1]["tasks"], serde_json::json!([]));
}

#[test]
fn stdio_daemon_redacts_custom_credentials_in_replies_and_persisted_errors() {
    const FIXTURE: &str = "fictional-daemon-auth-value";
    let root = tempfile::tempdir().unwrap();
    Command::new("git")
        .args(["init", "--quiet"])
        .current_dir(root.path())
        .status()
        .unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let store = runtime.block_on(async {
        wave_core::project::init(root.path()).await.unwrap();
        let mut config = wave_core::config::Config::load(root.path()).unwrap();
        config.models.deep.api_key_env = "WAVE_FIXTURE_DAEMON_AUTH".into();
        std::fs::write(
            root.path().join("waveos.toml"),
            toml::to_string(&config).unwrap(),
        )
        .unwrap();
        let store = wave_core::store::Store::open(root.path()).await.unwrap();
        store
            .insert(&wave_core::domain::Task::new(
                FIXTURE.into(),
                "fixture".into(),
                100,
                100,
            ))
            .await
            .unwrap();
        store
    });
    let lock = wave_core::workspace::Lock::acquire(
        &root
            .path()
            .join(format!(".waveos/locks/task-{FIXTURE}.lock")),
    )
    .unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_wave-daemon"))
        .arg("--root")
        .arg(root.path())
        .arg("--stdio")
        .env("WAVE_FIXTURE_DAEMON_AUTH", FIXTURE)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    writeln!(
        input,
        "{}",
        serde_json::json!({"method":"run","id":FIXTURE})
    )
    .unwrap();
    writeln!(input, "{}", serde_json::json!({"method":"shutdown"})).unwrap();
    drop(input);
    let output = child.wait_with_output().unwrap();
    drop(lock);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let lines = String::from_utf8(output.stdout).unwrap();
    let reply: serde_json::Value = serde_json::from_str(lines.lines().next().unwrap()).unwrap();
    let message = reply["error"].as_str().unwrap();
    assert!(message.contains("[REDACTED]"), "{message}");
    assert!(!lines.contains(FIXTURE), "{lines}");
    let events = runtime.block_on(store.events(FIXTURE)).unwrap();
    let errors: Vec<_> = events
        .iter()
        .filter(|event| event["kind"] == "execution_error")
        .collect();
    assert_eq!(errors.len(), 1);
    let persisted = errors[0]["payload"].as_str().unwrap();
    assert!(persisted.contains("[REDACTED]"), "{persisted}");
    assert!(!persisted.contains(FIXTURE), "{persisted}");
}
