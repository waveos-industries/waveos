#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use wave_core::{
    config::Config,
    context::{compact, slice},
    domain::{State, Tier},
    router::route,
};

#[test]
fn implementation_overrides_documentation_keywords() {
    assert_eq!(route("implement feature and update checkboxes"), Tier::Deep);
}

#[test]
fn unknown_tasks_use_deep_tier() {
    assert_eq!(route("Investigate something unusual"), Tier::Deep);
}

#[test]
fn mechanical_status_uses_fast_tier() {
    assert_eq!(route("update checkboxes"), Tier::Fast);
}

#[test]
fn task_cannot_skip_verification() {
    assert!(!State::Planned.can_transition(State::Done));
}

#[test]
fn slicing_keeps_global_constraints_and_requested_section() {
    let pack = slice(
        "GLOBAL\n<!-- section: auth -->\nAUTH\n<!-- section: billing -->\nBILL",
        &["auth".into()],
    )
    .unwrap();
    assert!(pack.contains("GLOBAL") && pack.contains("AUTH") && !pack.contains("BILL"));
}

#[test]
fn missing_section_is_an_error() {
    assert!(slice("GLOBAL", &["auth".into()]).is_err());
}

#[test]
fn compaction_handles_unicode_and_retains_tail() {
    let text = "erro 🦀\n".repeat(200);
    let result = compact(&text, 100);
    assert!(result.len() <= 100 && result.ends_with("erro 🦀\n"));
}

#[test]
fn defaults_are_valid_but_do_not_enable_paid_calls() {
    let config = Config::default();
    assert!(config.validate().is_ok());
    assert!(config.models.fast.command.is_empty());
}

#[test]
fn api_rejects_userinfo_that_disguises_external_http_host() {
    let mut config = Config::default();
    config.models.fast.endpoint = "http://127.0.0.1:80@external.invalid/chat".into();
    assert!(config.validate().is_err());
}

#[test]
fn context_uses_current_execution_workspace_contents() {
    let root = tempfile::tempdir().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("file.txt"), "old").unwrap();
    std::fs::write(workspace.path().join("file.txt"), "new").unwrap();
    let mut task = wave_core::domain::Task::new("TASK-1".into(), "implement".into(), 100, 100);
    task.adrs = vec!["file.txt".into()];
    let redactor = wave_core::redaction::Redactor::from_env(std::iter::empty());
    let pack =
        wave_core::context::task_pack_in(root.path(), workspace.path(), &task, 1000, &redactor)
            .unwrap();
    assert!(pack.contains("new") && !pack.contains("old"));
}

#[test]
fn context_refuses_symlinks_that_resolve_to_protected_files() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join(".env"), "fixture-private").unwrap();
    std::fs::write(root.path().join("server.pem"), "fixture-pem").unwrap();
    std::os::unix::fs::symlink(".env", root.path().join("notes.md")).unwrap();
    let redactor = wave_core::redaction::Redactor::from_env(std::iter::empty());
    for file in ["notes.md", "server.pem"] {
        let mut task = wave_core::domain::Task::new("TASK-1".into(), "implement".into(), 100, 100);
        task.adrs = vec![file.into()];
        let error = wave_core::context::task_pack(root.path(), &task, 10_000, &redactor)
            .err()
            .unwrap();
        assert!(error.to_string().contains("Protected"), "{file}: {error}");
    }
}

#[test]
fn typed_mode_and_transport_keep_the_stored_format() {
    use wave_core::{
        config::{Config, Transport},
        domain::{Task, WorkspaceMode},
    };
    let config: Config = toml::from_str(
        "[workspace]\ndefault_mode = \"worktree\"\n\n[models.fast]\ntransport = \"openai\"\n\n[models.deep]\ntransport = \"acp\"\n",
    )
    .unwrap();
    assert_eq!(config.workspace.default_mode, WorkspaceMode::Worktree);
    assert_eq!(config.models.fast.transport, Transport::Openai);
    assert_eq!(config.models.deep.transport, Transport::Acp);
    let written = toml::to_string_pretty(&config).unwrap();
    assert!(written.contains("default_mode = \"worktree\""), "{written}");
    assert!(written.contains("transport = \"openai\""), "{written}");
    assert!(written.contains("transport = \"acp\""), "{written}");
    assert!(toml::from_str::<Config>("[workspace]\ndefault_mode = \"detached\"\n").is_err());
    assert!(toml::from_str::<Config>("[models.fast]\ntransport = \"grpc\"\n").is_err());

    let mut legacy =
        serde_json::to_value(Task::new("TASK-1".into(), "fixture".into(), 100, 100)).unwrap();
    legacy["mode"] = "worktree".into();
    let task: Task = serde_json::from_value(legacy.clone()).unwrap();
    assert_eq!(task.mode, Some(WorkspaceMode::Worktree));
    assert_eq!(serde_json::to_value(&task).unwrap(), legacy);
    legacy["mode"] = serde_json::Value::Null;
    assert_eq!(
        serde_json::from_value::<Task>(legacy.clone()).unwrap().mode,
        None
    );
    legacy["mode"] = "detached".into();
    assert!(serde_json::from_value::<Task>(legacy).is_err());
}
