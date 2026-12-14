#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use std::process::{Command, Output};

fn wave(root: &std::path::Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_wave"))
        .arg("--root")
        .arg(root)
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn initializes_and_persists_tasks_across_invocations() {
    let root = tempfile::tempdir().unwrap();
    Command::new("git")
        .args(["init", "--quiet"])
        .current_dir(root.path())
        .status()
        .unwrap();
    assert!(wave(root.path(), &["init"]).status.success());
    let add = wave(
        root.path(),
        &[
            "task",
            "add",
            "implement result",
            "--id",
            "TASK-1",
            "--verify",
            r#"["test","-f","result.txt"]"#,
        ],
    );
    assert!(
        add.status.success(),
        "{}",
        String::from_utf8_lossy(&add.stderr)
    );
    let show = wave(root.path(), &["task", "show", "TASK-1"]);
    let value: serde_json::Value = serde_json::from_slice(&show.stdout).unwrap();
    assert_eq!(value["state"], "Planned");
}

#[test]
fn unknown_flag_fails_without_creating_project() {
    let root = tempfile::tempdir().unwrap();
    assert!(!wave(root.path(), &["init", "--unknown"]).status.success());
    assert!(!root.path().join("waveos.toml").exists());
}

fn initialized_root() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    Command::new("git")
        .args(["init", "--quiet"])
        .current_dir(root.path())
        .status()
        .unwrap();
    assert!(wave(root.path(), &["init"]).status.success());
    root
}

#[test]
fn profile_commands_manage_and_activate_profiles() {
    let root = initialized_root();
    assert!(
        wave(root.path(), &["profile", "create", "work", "Work"])
            .status
            .success()
    );
    assert!(
        wave(root.path(), &["profile", "use", "work"])
            .status
            .success()
    );
    let list = wave(root.path(), &["profile", "list", "--json"]);
    let value: serde_json::Value = serde_json::from_slice(&list.stdout).unwrap();
    let active: Vec<_> = value
        .as_array()
        .unwrap()
        .iter()
        .filter(|profile| profile["active"] == true)
        .collect();
    assert_eq!(active.len(), 1);
    assert_eq!(active[0]["id"], "work");
    assert!(
        !wave(root.path(), &["profile", "delete", "work"])
            .status
            .success()
    );
    assert!(
        !wave(root.path(), &["profile", "delete", "default"])
            .status
            .success()
    );
    assert!(
        wave(root.path(), &["profile", "use", "default"])
            .status
            .success()
    );
    assert!(
        wave(root.path(), &["profile", "delete", "work"])
            .status
            .success()
    );
}

#[test]
fn extension_and_marketplace_cli_commands_work_end_to_end() {
    let root = initialized_root();
    let ext_dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(ext_dir.path().join(".claude-plugin")).unwrap();
    std::fs::create_dir_all(ext_dir.path().join("skills/check")).unwrap();
    std::fs::write(
        ext_dir.path().join("skills/check/SKILL.md"),
        "# Check\nVerify build.\n",
    )
    .unwrap();
    std::fs::write(
        ext_dir.path().join(".claude-plugin/plugin.json"),
        serde_json::json!({
            "name": "cli-ext",
            "version": "1.0.0",
            "description": "CLI test plugin"
        })
        .to_string(),
    )
    .unwrap();

    let catalog_dir = tempfile::tempdir().unwrap();
    std::fs::write(
        catalog_dir.path().join("marketplace.json"),
        serde_json::json!({
            "plugins": [{
                "name": "cli-ext",
                "description": "CLI test plugin",
                "version": "1.0.0",
                "source": ext_dir.path().to_string_lossy()
            }]
        })
        .to_string(),
    )
    .unwrap();

    let add_src = wave(
        root.path(),
        &[
            "marketplace",
            "sources",
            "add",
            "local-plugins",
            &format!("file://{}", catalog_dir.path().display()),
        ],
    );
    assert!(
        add_src.status.success(),
        "{}",
        String::from_utf8_lossy(&add_src.stderr)
    );

    let search = wave(root.path(), &["marketplace", "search", "--json", "cli-ext"]);
    assert!(search.status.success());
    let page: serde_json::Value = serde_json::from_slice(&search.stdout).unwrap();
    assert_eq!(page["items"].as_array().unwrap().len(), 1);

    let install = wave(
        root.path(),
        &[
            "extension",
            "install",
            &ext_dir.path().to_string_lossy(),
            "--tier",
            "official",
        ],
    );
    assert!(
        install.status.success(),
        "{}",
        String::from_utf8_lossy(&install.stderr)
    );

    let list = wave(root.path(), &["extension", "list", "--json"]);
    assert!(list.status.success());
    let items: serde_json::Value = serde_json::from_slice(&list.stdout).unwrap();
    assert_eq!(items[0]["extension"]["name"], "cli-ext");
    assert_eq!(items[0]["enabled_for_active"], true);

    assert!(
        wave(root.path(), &["extension", "disable", "cli-ext"])
            .status
            .success()
    );
    assert!(
        wave(root.path(), &["extension", "remove", "cli-ext"])
            .status
            .success()
    );
}

#[test]
fn run_history_is_listed_for_a_task() {
    let root = initialized_root();
    assert!(
        wave(root.path(), &["task", "add", "fixture", "--id", "TASK-1"])
            .status
            .success()
    );
    assert!(
        !wave(root.path(), &["task", "run", "TASK-1"])
            .status
            .success()
    );
    let runs = wave(root.path(), &["task", "runs", "TASK-1"]);
    assert!(
        runs.status.success(),
        "{}",
        String::from_utf8_lossy(&runs.stderr)
    );
    let value: serde_json::Value = serde_json::from_slice(&runs.stdout).unwrap();
    assert_eq!(value["runs"][0]["run"]["outcome"], "failed");
    assert!(
        !wave(root.path(), &["session", "turns", "SES-missing"])
            .status
            .success()
    );
}

#[test]
fn agents_are_published_resolved_and_deleted() {
    let root = initialized_root();
    let file = root.path().join("agent.json");
    std::fs::write(
        &file,
        r#"{"id":"builder","name":"Builder","tier":"deep","model":{"command":["agent"]},"instructions":"Keep it small"}"#,
    )
    .unwrap();
    let published = wave(root.path(), &["agent", "publish", file.to_str().unwrap()]);
    assert!(
        published.status.success(),
        "{}",
        String::from_utf8_lossy(&published.stderr)
    );
    let conflict = wave(root.path(), &["agent", "publish", file.to_str().unwrap()]);
    assert!(!conflict.status.success());
    let resolved = wave(root.path(), &["agent", "resolve", "builder"]);
    let value: serde_json::Value = serde_json::from_slice(&resolved.stdout).unwrap();
    assert_eq!(value["revision"], 1);
    assert_eq!(value["instructions"], "Keep it small");
    assert!(
        wave(root.path(), &["agent", "delete", "builder"])
            .status
            .success()
    );
    assert!(
        !wave(root.path(), &["agent", "resolve", "builder"])
            .status
            .success()
    );
}

#[test]
fn loops_are_published_started_and_inspected() {
    let root = initialized_root();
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
    let outside = tempfile::tempdir().unwrap();
    let file = outside.path().join("loop.json");
    std::fs::write(
        &file,
        r#"{"id":"check","name":"Check","prompt":"keep it green","verify":["true"],"cost_ceiling_micros":1000,"token_budget":1000}"#,
    )
    .unwrap();
    let published = wave(root.path(), &["loop", "publish", file.to_str().unwrap()]);
    assert!(
        published.status.success(),
        "{}",
        String::from_utf8_lossy(&published.stderr)
    );
    let started = wave(root.path(), &["loop", "start", "check", "request-1"]);
    let value: serde_json::Value = serde_json::from_slice(&started.stdout).unwrap();
    assert_eq!(value["outcome"], "no_op", "{value}");
    let shown = wave(
        root.path(),
        &["loop", "show", value["id"].as_str().unwrap()],
    );
    let detail: serde_json::Value = serde_json::from_slice(&shown.stdout).unwrap();
    assert_eq!(detail["balance"]["limit"]["tokens"], 1000);
    assert!(
        !wave(root.path(), &["loop", "approve", "missing", "1"])
            .status
            .success()
    );
}

#[test]
fn connections_are_managed_from_the_command_line() {
    let root = initialized_root();
    let listed = wave(root.path(), &["connection", "list"]);
    assert!(
        listed.status.success(),
        "{}",
        String::from_utf8_lossy(&listed.stderr)
    );
    let value: serde_json::Value = serde_json::from_slice(&listed.stdout).unwrap();
    assert_eq!(value, serde_json::json!([]));
    assert!(
        !wave(
            root.path(),
            &["connection", "bind", "work", "missing", "api"]
        )
        .status
        .success()
    );
    assert!(
        !wave(root.path(), &["connection", "inspect", "work"])
            .status
            .success()
    );
}

#[test]
fn automations_are_managed_and_listed_from_the_cli() {
    let root = initialized_root();
    assert!(
        wave(
            root.path(),
            &[
                "task",
                "add",
                "template",
                "--id",
                "TEMPLATE",
                "--verify",
                r#"["true"]"#,
            ],
        )
        .status
        .success()
    );
    let path = root.path().join("nightly.json");
    std::fs::write(
        &path,
        r#"{"id":"nightly","title":"Nightly","task_id":"TEMPLATE","interval_secs":60,"enabled":true,"max_runs":2,"remaining_micros":100000000}"#,
    )
    .unwrap();
    let set = wave(root.path(), &["automation", "set", path.to_str().unwrap()]);
    assert!(
        set.status.success(),
        "{}",
        String::from_utf8_lossy(&set.stderr)
    );
    assert!(
        wave(root.path(), &["automation", "disable", "nightly"])
            .status
            .success()
    );
    let list = wave(root.path(), &["automation", "list"]);
    let value: serde_json::Value = serde_json::from_slice(&list.stdout).unwrap();
    assert_eq!(value[0]["enabled"], false);
    let history = wave(root.path(), &["automation", "history", "nightly"]);
    let value: serde_json::Value = serde_json::from_slice(&history.stdout).unwrap();
    assert_eq!(value["firings"], serde_json::json!([]));
}

#[test]
fn listed_task_id_can_be_shown() {
    let root = initialized_root();
    assert!(
        wave(root.path(), &["task", "add", "listed"])
            .status
            .success()
    );
    let list = wave(root.path(), &["task", "list"]);
    let text = String::from_utf8(list.stdout).unwrap();
    let id = text
        .lines()
        .nth(1)
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap();
    assert!(wave(root.path(), &["task", "show", id]).status.success());
}

#[test]
fn help_and_unknown_commands_work_outside_a_project() {
    let root = tempfile::tempdir().unwrap();
    let help = wave(root.path(), &["help"]);
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("wave [--root PATH] init"));
    let unknown = wave(root.path(), &["frobnicate"]);
    assert!(!unknown.status.success());
    let message = String::from_utf8_lossy(&unknown.stderr);
    assert!(message.contains("Unknown command: frobnicate"), "{message}");
    let status = wave(root.path(), &["status"]);
    assert!(!status.status.success());
    let message = String::from_utf8_lossy(&status.stderr);
    assert!(message.contains("wave init"), "{message}");
    assert!(!message.contains("os error"), "{message}");
}

#[test]
fn init_from_a_subdirectory_initializes_the_repository_root() {
    let root = tempfile::tempdir().unwrap();
    Command::new("git")
        .args(["init", "--quiet"])
        .current_dir(root.path())
        .status()
        .unwrap();
    let nested = root.path().join("src/module");
    std::fs::create_dir_all(&nested).unwrap();
    let init = wave(&nested, &["init"]);
    assert!(
        init.status.success(),
        "{}",
        String::from_utf8_lossy(&init.stderr)
    );
    assert!(root.path().join("waveos.toml").is_file());
    assert!(!nested.join("waveos.toml").exists());
    let status = wave(&nested, &["status", "--json"]);
    assert!(
        status.status.success(),
        "{}",
        String::from_utf8_lossy(&status.stderr)
    );
}

#[test]
fn ui_on_a_busy_port_suggests_another_port() {
    let root = initialized_root();
    let busy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = busy.local_addr().unwrap().port().to_string();
    let ui = wave(root.path(), &["ui", "--port", &port]);
    assert!(!ui.status.success());
    let message = String::from_utf8_lossy(&ui.stderr);
    assert!(message.contains("--port"), "{message}");
    assert!(!message.contains("os error"), "{message}");
}

#[test]
fn daemon_start_reports_why_the_daemon_exited() {
    let root = initialized_root();
    std::fs::create_dir_all(root.path().join(".waveos/locks")).unwrap();
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.path().join(".waveos/locks/daemon.lock"))
        .unwrap();
    lock.try_lock().unwrap();
    let start = wave(root.path(), &["daemon", "start"]);
    assert!(!start.status.success());
    let message = String::from_utf8_lossy(&start.stderr);
    assert!(message.contains("daemon.lock"), "{message}");
}
