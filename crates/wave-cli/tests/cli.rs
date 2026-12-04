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
