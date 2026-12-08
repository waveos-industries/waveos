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

#[test]
fn runtime_registry_resolves_launch_command_and_rejects_bad_references() {
    use wave_core::config::Config;
    let config: Config = toml::from_str(
        "[runtimes.gemini]\ncommand = [\"gemini\", \"--acp\"]\n\n[models.deep]\nruntime = \"gemini\"\n",
    )
    .unwrap();
    config.validate().unwrap();
    assert_eq!(
        config.launch(&config.models.deep).command,
        vec!["gemini".to_string(), "--acp".to_string()]
    );

    let legacy: Config = toml::from_str("[models.deep]\ncommand = [\"codex-acp\"]\n").unwrap();
    legacy.validate().unwrap();
    assert_eq!(
        legacy.launch(&legacy.models.deep).command,
        vec!["codex-acp".to_string()]
    );

    let unknown: Config = toml::from_str("[models.deep]\nruntime = \"missing\"\n").unwrap();
    assert!(unknown.validate().is_err());

    let both: Config = toml::from_str(
        "[runtimes.a]\ncommand = [\"a\"]\n\n[models.deep]\nruntime = \"a\"\ncommand = [\"b\"]\n",
    )
    .unwrap();
    assert!(both.validate().is_err());

    let empty: Config = toml::from_str("[runtimes.a]\ncommand = []\n").unwrap();
    assert!(empty.validate().is_err());
}

#[test]
fn runtime_env_policy_defaults_to_filtered_and_legacy_commands_inherit() {
    use wave_core::config::{Config, EnvPolicy};
    let config: Config = toml::from_str(
        "[runtimes.gemini]\ncommand = [\"gemini\", \"--acp\"]\npass_env = [\"GEMINI_API_KEY\"]\n[runtimes.gemini.env]\nMODE = \"x\"\n\n[models.deep]\nruntime = \"gemini\"\n\n[models.fast]\ncommand = [\"codex-acp\"]\n",
    )
    .unwrap();
    let deep = config.launch(&config.models.deep);
    assert_eq!(deep.env_policy, EnvPolicy::Filtered);
    assert_eq!(deep.pass_env, vec!["GEMINI_API_KEY".to_string()]);
    assert_eq!(deep.env, vec![("MODE".to_string(), "x".to_string())]);
    let fast = config.launch(&config.models.fast);
    assert_eq!(fast.env_policy, EnvPolicy::Inherit);
}

#[test]
fn builtin_runtime_presets_resolve_by_id_and_alias_and_can_be_overridden() {
    use wave_core::{config::Config, runtimes};
    let config: Config = toml::from_str("[models.deep]\nruntime = \"gemini-cli\"\n").unwrap();
    config.validate().unwrap();
    let launch = config.launch(&config.models.deep);
    assert_eq!(
        launch.command,
        vec!["gemini".to_string(), "--acp".to_string()]
    );
    assert!(launch.pass_env.contains(&"GEMINI_API_KEY".to_string()));

    let copilot: Config = toml::from_str("[models.fast]\nruntime = \"copilot\"\n").unwrap();
    assert_eq!(
        copilot.launch(&copilot.models.fast).auth_method.as_deref(),
        Some("copilot-login")
    );

    let overridden: Config = toml::from_str(
        "[runtimes.gemini]\ncommand = [\"/opt/gemini\", \"--acp\"]\n\n[models.deep]\nruntime = \"gemini\"\n",
    )
    .unwrap();
    assert_eq!(
        overridden.launch(&overridden.models.deep).command[0],
        "/opt/gemini"
    );

    let mut ids: Vec<&str> = runtimes::presets().iter().map(|p| p.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), runtimes::presets().len());
    assert!(
        runtimes::presets()
            .iter()
            .all(|preset| !preset.command.is_empty())
    );
}

#[test]
fn model_flag_runtimes_pass_the_model_as_a_launch_argument() {
    use wave_core::config::Config;
    let config: Config =
        toml::from_str("[models.deep]\nruntime = \"cursor\"\nname = \"gpt-5\"\n").unwrap();
    config.validate().unwrap();
    let launch = config.launch(&config.models.deep);
    assert_eq!(
        launch.command,
        vec![
            "cursor-agent".to_string(),
            "--model".to_string(),
            "gpt-5".to_string(),
            "acp".to_string()
        ]
    );
    assert!(launch.model.is_empty());

    let unnamed: Config = toml::from_str("[models.deep]\nruntime = \"cursor\"\n").unwrap();
    let launch = unnamed.launch(&unnamed.models.deep);
    assert_eq!(
        launch.command,
        vec!["cursor-agent".to_string(), "acp".to_string()]
    );

    let gemini: Config =
        toml::from_str("[models.deep]\nruntime = \"gemini\"\nname = \"pro\"\n").unwrap();
    let launch = gemini.launch(&gemini.models.deep);
    assert_eq!(launch.model, "pro");
    assert_eq!(
        launch.command,
        vec!["gemini".to_string(), "--acp".to_string()]
    );

    let duplicated: Config = toml::from_str(
        "[runtimes.c]\ncommand = [\"cursor-agent\", \"--model\", \"x\", \"acp\"]\nmodel_flag = \"--model\"\n",
    )
    .unwrap();
    assert!(duplicated.validate().is_err());
}

#[test]
fn gateway_presets_materialize_pi_settings_without_writing_the_key() {
    use wave_core::config::Config;
    let config: Config = toml::from_str(
        "[models.fast]\nruntime = \"openrouter\"\n\n[models.deep]\nruntime = \"xai\"\nname = \"grok-4\"\n",
    )
    .unwrap();
    config.validate().unwrap();
    let dir = tempfile::tempdir().unwrap();

    let mut fast = config.launch(&config.models.fast);
    assert!(fast.model.is_empty());
    assert_eq!(fast.command[0], "npx");
    assert!(fast.pass_env.contains(&"OPENROUTER_API_KEY".to_string()));
    fast.prepare(dir.path()).unwrap();
    let pi_dir = dir.path().join("pi");
    let settings: serde_json::Value =
        serde_json::from_slice(&std::fs::read(pi_dir.join("settings.json")).unwrap()).unwrap();
    assert_eq!(settings["defaultProvider"], "openrouter");
    assert_eq!(settings["defaultModel"], "openai/gpt-5.4");
    let models = std::fs::read_to_string(pi_dir.join("models.json")).unwrap();
    assert!(models.contains("$OPENROUTER_API_KEY"), "{models}");
    assert!(
        fast.env.iter().any(
            |(name, value)| name == "PI_CODING_AGENT_DIR" && value == &pi_dir.to_string_lossy()
        )
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode =
            |path: &std::path::Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&pi_dir), 0o700);
        assert_eq!(mode(&pi_dir.join("models.json")), 0o600);
    }

    let other = tempfile::tempdir().unwrap();
    let mut deep = config.launch(&config.models.deep);
    deep.prepare(other.path()).unwrap();
    let settings: serde_json::Value =
        serde_json::from_slice(&std::fs::read(other.path().join("pi/settings.json")).unwrap())
            .unwrap();
    assert_eq!(settings["defaultProvider"], "xai");
    assert_eq!(settings["defaultModel"], "grok-4");

    let custom: Config = toml::from_str(
        "[runtimes.local]\ncommand = [\"npx\", \"--yes\", \"pi-acp\"]\nharness = \"pi\"\nprovider = \"ollama\"\nbase_url = \"http://localhost:11434/v1\"\napi = \"openai-completions\"\n\n[models.deep]\nruntime = \"local\"\n",
    )
    .unwrap();
    custom.validate().unwrap();
    let mut launch = custom.launch(&custom.models.deep);
    assert!(launch.prepare(dir.path()).is_err());

    let missing_provider: Config =
        toml::from_str("[runtimes.bad]\ncommand = [\"pi-acp\"]\nharness = \"pi\"\n").unwrap();
    assert!(missing_provider.validate().is_err());
}

#[test]
fn antigravity_preset_authenticates_over_acp_and_has_a_platform_command() {
    use wave_core::config::Config;
    let config: Config = toml::from_str("[models.deep]\nruntime = \"agy\"\n").unwrap();
    config.validate().unwrap();
    let launch = config.launch(&config.models.deep);
    assert!(launch.command[0].starts_with("agy_acp_server"));
    assert_eq!(launch.auth_method.as_deref(), Some("oauth-personal"));
}
