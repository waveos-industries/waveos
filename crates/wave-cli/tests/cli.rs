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
