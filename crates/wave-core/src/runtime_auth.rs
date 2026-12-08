use crate::config::{Config, EnvPolicy, Runtime};
use serde::Serialize;
use std::{
    collections::HashMap,
    path::PathBuf,
    process::Stdio,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
use tokio::{io::AsyncReadExt, process::Command};

const PROBE_TIMEOUT: Duration = Duration::from_secs(30);
const OUTPUT_LIMIT: usize = 4096;
const CACHE_TTL: Duration = Duration::from_secs(30);
const CACHE_CAPACITY: usize = 128;

static CACHE: OnceLock<Mutex<HashMap<String, (Instant, AuthReport)>>> = OnceLock::new();

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthState {
    Authenticated,
    NeedsLogin,
    RateLimited,
    PermissionDenied,
    Transient,
    CliMissing,
    Unverified,
    Unknown,
}

#[derive(Debug, Clone, Serialize)]
pub struct AuthReport {
    pub runtime: String,
    pub state: AuthState,
    pub executable: Option<String>,
    pub credentials_present: Vec<String>,
    pub credentials_missing: Vec<String>,
    pub action: &'static str,
}

fn has_word(text: &str, word: &str) -> bool {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|part| part == word)
}

pub fn classify_output(success: bool, output: &str) -> AuthState {
    let text = output.to_ascii_lowercase();
    if has_word(&text, "429") || text.contains("rate limit") || text.contains("rate_limit") {
        return AuthState::RateLimited;
    }
    if has_word(&text, "403") || text.contains("forbidden") || text.contains("entitlement") {
        return AuthState::PermissionDenied;
    }
    if text.contains("timed out")
        || text.contains("timeout")
        || has_word(&text, "502")
        || has_word(&text, "503")
        || has_word(&text, "504")
        || has_word(&text, "529")
    {
        return AuthState::Transient;
    }
    if has_word(&text, "401")
        || text.contains("not logged in")
        || text.contains("not authenticated")
        || text.contains("invalid api key")
        || text.contains("login required")
        || text.contains("please log in")
        || text.contains("please login")
    {
        return AuthState::NeedsLogin;
    }
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(output.trim())
        && let Some(logged_in) = value.get("loggedIn").and_then(serde_json::Value::as_bool)
    {
        return if logged_in {
            AuthState::Authenticated
        } else {
            AuthState::NeedsLogin
        };
    }
    if success && (text.contains("logged in") || text.contains("authenticated")) {
        return AuthState::Authenticated;
    }
    AuthState::Unknown
}

pub fn find_executable(name: &str, path_var: &str) -> Option<PathBuf> {
    if name.contains('/') {
        let candidate = PathBuf::from(name);
        return candidate.is_file().then_some(candidate);
    }
    std::env::split_paths(path_var)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

fn action(state: AuthState, runtime: &Runtime) -> &'static str {
    match state {
        AuthState::Authenticated => "none",
        AuthState::NeedsLogin => "login",
        AuthState::RateLimited | AuthState::Transient => "retry",
        AuthState::PermissionDenied => "inspect",
        AuthState::CliMissing => "install_cli",
        AuthState::Unverified | AuthState::Unknown => {
            if runtime.pass_env.is_empty() {
                "inspect"
            } else {
                "bind_credential_or_login"
            }
        }
    }
}

async fn run_status(command: &[String], environment: Vec<(String, String)>) -> (bool, String) {
    let Some((program, arguments)) = command.split_first() else {
        return (false, String::new());
    };
    let spawned = Command::new(program)
        .args(arguments)
        .env_clear()
        .envs(environment)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn();
    let Ok(mut child) = spawned else {
        return (false, String::new());
    };
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    let work = async {
        let mut out = Vec::new();
        let mut err = Vec::new();
        if let Some(pipe) = stdout.as_mut() {
            let _ = pipe.take(OUTPUT_LIMIT as u64).read_to_end(&mut out).await;
        }
        if let Some(pipe) = stderr.as_mut() {
            let _ = pipe.take(OUTPUT_LIMIT as u64).read_to_end(&mut err).await;
        }
        let status = child.wait().await.ok();
        out.extend_from_slice(&err);
        (
            status.is_some_and(|s| s.success()),
            String::from_utf8_lossy(&out).into_owned(),
        )
    };
    tokio::time::timeout(PROBE_TIMEOUT, work)
        .await
        .unwrap_or((false, "timed out".into()))
}

pub async fn check(config: &Config, id: &str) -> Option<AuthReport> {
    let runtime = config.resolve_runtime(id)?;
    let parent: Vec<(String, String)> = std::env::vars().collect();
    let path_var = parent
        .iter()
        .find(|(name, _)| name == "PATH")
        .map_or("", |(_, value)| value.as_str())
        .to_owned();
    let launch = wave_acp::Launch {
        env_policy: match runtime.env_policy {
            EnvPolicy::Inherit => wave_acp::EnvPolicy::Inherit,
            EnvPolicy::Filtered => wave_acp::EnvPolicy::Filtered,
        },
        env: &runtime
            .env
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect::<Vec<_>>(),
        pass_env: &runtime.pass_env,
        auth_method: None,
    };
    let environment = wave_acp::child_environment(&launch, parent.clone());
    let (present, missing): (Vec<String>, Vec<String>) = runtime
        .pass_env
        .iter()
        .cloned()
        .partition(|name| parent.iter().any(|(n, v)| n == name && !v.is_empty()));
    let probe_command = if runtime.auth_status.is_empty() {
        &runtime.command
    } else {
        &runtime.auth_status
    };
    let executable = probe_command
        .first()
        .and_then(|name| find_executable(name, &path_var));
    let state = if executable.is_none() {
        AuthState::CliMissing
    } else if runtime.auth_status.is_empty() {
        if present.is_empty() {
            AuthState::Unverified
        } else {
            AuthState::Authenticated
        }
    } else {
        let (success, output) = run_status(&runtime.auth_status, environment).await;
        match classify_output(success, &output) {
            AuthState::Unknown if !present.is_empty() => AuthState::Authenticated,
            other => other,
        }
    };
    Some(AuthReport {
        runtime: id.to_owned(),
        state,
        executable: executable
            .and_then(|path| path.file_name().map(|n| n.to_string_lossy().into_owned())),
        credentials_present: present,
        credentials_missing: missing,
        action: action(state, &runtime),
    })
}

fn fingerprint(id: &str, runtime: &Runtime) -> String {
    let present: Vec<bool> = runtime
        .pass_env
        .iter()
        .map(|name| std::env::var(name).is_ok_and(|value| !value.is_empty()))
        .collect();
    format!(
        "{id}|{:?}|{:?}|{:?}|{:?}|{:?}|{present:?}",
        runtime.command, runtime.auth_status, runtime.pass_env, runtime.env_policy, runtime.env
    )
}

pub async fn check_cached(config: &Config, id: &str, refresh: bool) -> Option<AuthReport> {
    let runtime = config.resolve_runtime(id)?;
    let key = fingerprint(id, &runtime);
    let cache = CACHE.get_or_init(Default::default);
    if !refresh
        && let Ok(guard) = cache.lock()
        && let Some((stored, report)) = guard.get(&key)
        && stored.elapsed() < CACHE_TTL
    {
        return Some(report.clone());
    }
    let report = check(config, id).await?;
    if let Ok(mut guard) = cache.lock() {
        guard.retain(|_, (stored, _)| stored.elapsed() < CACHE_TTL);
        if guard.len() >= CACHE_CAPACITY {
            guard.clear();
        }
        guard.insert(key, (Instant::now(), report.clone()));
    }
    Some(report)
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelEntry {
    pub id: String,
    pub name: String,
    pub current: bool,
}

pub async fn discover_models(
    config: &Config,
    id: &str,
    cwd: &std::path::Path,
) -> crate::Result<Vec<ModelEntry>> {
    let runtime = config
        .resolve_runtime(id)
        .ok_or_else(|| crate::Error::NotFound(format!("Unknown runtime: {id}")))?;
    let env: Vec<(String, String)> = runtime
        .env
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let launch = wave_acp::Launch {
        env_policy: match runtime.env_policy {
            EnvPolicy::Inherit => wave_acp::EnvPolicy::Inherit,
            EnvPolicy::Filtered => wave_acp::EnvPolicy::Filtered,
        },
        env: &env,
        pass_env: &runtime.pass_env,
        auth_method: runtime.auth_method.as_deref(),
    };
    let models = wave_acp::discover_models(wave_acp::Request {
        command: &runtime.command,
        cwd,
        prompt: "",
        model: "",
        approved_tools: &[],
        mcp_servers: &[],
        timeout: Duration::from_secs(60),
        output_limit: OUTPUT_LIMIT,
        prefer_read_only: false,
        steer: None,
        launch,
    })
    .await
    .map_err(|error| crate::Error::Invalid(error.to_string()))?;
    Ok(models
        .into_iter()
        .map(|model| ModelEntry {
            id: model.id,
            name: model.name,
            current: model.current,
        })
        .collect())
}
