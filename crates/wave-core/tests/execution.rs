#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use std::{process::Command, time::Duration};
use wave_core::{domain::WorkspaceMode, process::run_command, workspace::Workspace};

#[tokio::test]
async fn command_reports_failure_and_output() {
    let dir = tempfile::tempdir().unwrap();
    let output = run_command(
        &["sh".into(), "-c".into(), "echo broken; exit 7".into()],
        dir.path(),
        Duration::from_secs(2),
        100,
    )
    .await
    .unwrap();
    assert_eq!(output.exit_code, Some(7));
    assert!(output.output.contains("broken"));
}

#[tokio::test]
async fn command_times_out() {
    let dir = tempfile::tempdir().unwrap();
    assert!(
        run_command(
            &["sleep".into(), "5".into()],
            dir.path(),
            Duration::from_millis(50),
            100
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn branch_has_exclusive_writer() {
    let dir = tempfile::tempdir().unwrap();
    Command::new("git")
        .args(["init", "--quiet"])
        .current_dir(dir.path())
        .status()
        .unwrap();
    let first = Workspace::acquire(dir.path(), "TASK-1", WorkspaceMode::Branch)
        .await
        .unwrap();
    assert!(
        Workspace::acquire(dir.path(), "TASK-2", WorkspaceMode::Branch)
            .await
            .is_err()
    );
    drop(first);
    assert!(
        Workspace::acquire(dir.path(), "TASK-2", WorkspaceMode::Branch)
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn dropping_execution_kills_subprocess_tree() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_owned();
    let operation = tokio::spawn(async move {
        run_command(
            &[
                "sh".into(),
                "-c".into(),
                "sleep 60 & echo $! > child.pid; wait".into(),
            ],
            &path,
            Duration::from_secs(120),
            100,
        )
        .await
    });
    for _ in 0..100 {
        if dir.path().join("child.pid").exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let pid = std::fs::read_to_string(dir.path().join("child.pid")).unwrap();
    operation.abort();
    let _ = operation.await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let alive = Command::new("/bin/kill")
        .args(["-0", pid.trim()])
        .output()
        .unwrap()
        .status
        .success();
    if alive {
        let _ = Command::new("/bin/kill")
            .args(["-KILL", pid.trim()])
            .output();
    }
    assert!(!alive);
}

#[tokio::test]
async fn fingerprint_covers_changes_before_a_large_diff_tail() {
    let dir = tempfile::tempdir().unwrap();
    for file in ["a.txt", "z.txt"] {
        std::fs::write(dir.path().join(file), "base\n").unwrap();
    }
    for args in [
        vec!["init", "--quiet"],
        vec!["add", "a.txt", "z.txt"],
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
            Command::new("git")
                .args(args)
                .current_dir(dir.path())
                .output()
                .unwrap()
                .status
                .success()
        );
    }
    let workspace = Workspace::acquire(dir.path(), "TASK-1", WorkspaceMode::Branch)
        .await
        .unwrap();
    std::fs::write(dir.path().join("a.txt"), "first\n").unwrap();
    std::fs::write(dir.path().join("z.txt"), "z".repeat(2_000_000)).unwrap();
    let first = workspace.fingerprint().await.unwrap();
    std::fs::write(dir.path().join("a.txt"), "second\n").unwrap();
    assert_ne!(first, workspace.fingerprint().await.unwrap());
}

#[tokio::test]
async fn worktree_changes_are_isolated_from_main_checkout() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("file.txt"), "base").unwrap();
    for args in [
        vec!["init", "--quiet"],
        vec!["add", "file.txt"],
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
            Command::new("git")
                .args(args)
                .current_dir(dir.path())
                .output()
                .unwrap()
                .status
                .success()
        );
    }
    let workspace = Workspace::acquire(dir.path(), "TASK-1", WorkspaceMode::Worktree)
        .await
        .unwrap();
    std::fs::write(workspace.path.join("file.txt"), "task").unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.path().join("file.txt")).unwrap(),
        "base"
    );
    let main = Workspace::acquire(dir.path(), "TASK-2", WorkspaceMode::Branch)
        .await
        .unwrap();
    assert!(
        main.ensure_dependency_integrated(&workspace.path)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_task_worktree_can_be_recreated_after_it_was_removed() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("file.txt"), "base").unwrap();
    let identity = [
        "-c",
        "user.name=Fixture",
        "-c",
        "user.email=fixture@example.invalid",
    ];
    for args in [
        vec!["init", "--quiet"],
        vec!["add", "file.txt"],
        [identity.as_slice(), &["commit", "-m", "initial"]].concat(),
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
    let workspace = Workspace::acquire(dir.path(), "TASK-1", WorkspaceMode::Worktree)
        .await
        .unwrap();
    let path = workspace.path.clone();
    std::fs::write(path.join("file.txt"), "task").unwrap();
    assert!(
        Command::new("git")
            .args(identity)
            .args(["commit", "-am", "task work"])
            .current_dir(&path)
            .output()
            .unwrap()
            .status
            .success()
    );
    drop(workspace);
    Workspace::remove_worktree(dir.path(), "TASK-1")
        .await
        .unwrap();
    assert!(!path.exists());
    let again = Workspace::acquire(dir.path(), "TASK-1", WorkspaceMode::Worktree)
        .await
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(again.path.join("file.txt")).unwrap(),
        "task"
    );
    drop(again);
    std::fs::remove_dir_all(&path).unwrap();
    assert!(
        Workspace::acquire(dir.path(), "TASK-1", WorkspaceMode::Worktree)
            .await
            .is_ok()
    );
}
