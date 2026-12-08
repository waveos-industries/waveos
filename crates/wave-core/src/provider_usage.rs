use crate::{Error, Result, config::Config, net};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    process::Stdio,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::Command,
};

const RESPONSE_LIMIT: usize = 256 * 1024;
const HTTP_TIMEOUT: Duration = Duration::from_secs(10);
const CACHE_TTL: Duration = Duration::from_secs(300);
const OPENROUTER_BASE: &str = "https://openrouter.ai";
const VERCEL_BASE: &str = "https://ai-gateway.vercel.sh";

static CACHE: OnceLock<Mutex<HashMap<String, (Instant, UsageSnapshot)>>> = OnceLock::new();

#[derive(Debug, Clone, Serialize)]
pub struct UsageWindow {
    pub id: &'static str,
    pub label: &'static str,
    pub used_percent: Option<f64>,
    pub duration_secs: Option<i64>,
    pub resets_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UsageSnapshot {
    pub runtime: String,
    pub source: &'static str,
    pub plan: Option<String>,
    pub windows: Vec<UsageWindow>,
    pub balance_usd: Option<f64>,
    pub spend_used_usd: Option<f64>,
    pub spend_limit_usd: Option<f64>,
    pub collected_at: i64,
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
    .filter(|n| n.is_finite())
}

fn empty(runtime: &str, source: &'static str) -> UsageSnapshot {
    UsageSnapshot {
        runtime: runtime.to_owned(),
        source,
        plan: None,
        windows: Vec::new(),
        balance_usd: None,
        spend_used_usd: None,
        spend_limit_usd: None,
        collected_at: now(),
    }
}

pub fn decode_codex(limits: &Value) -> Result<UsageSnapshot> {
    let mut snapshot = empty("codex", "codex app-server");
    snapshot.plan = limits
        .get("planType")
        .and_then(Value::as_str)
        .filter(|p| !p.is_empty())
        .map(str::to_owned);
    for (field, id, label) in [
        ("primary", "session", "Session"),
        ("secondary", "weekly", "Weekly"),
    ] {
        let Some(window) = limits.get(field).filter(|w| w.is_object()) else {
            continue;
        };
        let percent = window.get("usedPercent").and_then(number);
        if percent.is_some_and(|p| p < 0.0) {
            return Err(Error::Invalid(
                "Codex returned an invalid usage window".into(),
            ));
        }
        snapshot.windows.push(UsageWindow {
            id,
            label,
            used_percent: percent,
            duration_secs: window
                .get("windowDurationMins")
                .and_then(Value::as_i64)
                .map(|m| m * 60),
            resets_at: window.get("resetsAt").and_then(Value::as_i64),
        });
    }
    snapshot.balance_usd = limits.pointer("/credits/balance").and_then(number);
    if snapshot.windows.is_empty() && snapshot.balance_usd.is_none() {
        return Err(Error::Invalid("Codex returned no usage data".into()));
    }
    Ok(snapshot)
}

async fn rpc(
    stdin: &mut tokio::process::ChildStdin,
    reader: &mut tokio::io::Lines<BufReader<tokio::process::ChildStdout>>,
    id: u64,
    method: &str,
    params: Value,
    timeout: Duration,
) -> Result<Value> {
    let line = serde_json::to_string(&json!({"id": id, "method": method, "params": params}))?;
    stdin.write_all(line.as_bytes()).await?;
    stdin.write_all(b"\n").await?;
    stdin.flush().await?;
    let wait = async {
        while let Some(text) = reader.next_line().await? {
            let message: Value = serde_json::from_str(&text)?;
            if message.get("method").is_some() || message.get("id") != Some(&json!(id)) {
                continue;
            }
            if message.get("error").is_some_and(|e| !e.is_null()) {
                return Err(Error::Invalid(format!("Codex rejected {method}")));
            }
            return Ok(message.get("result").cloned().unwrap_or(Value::Null));
        }
        Err(Error::Invalid(
            "Codex app-server closed unexpectedly".into(),
        ))
    };
    tokio::time::timeout(timeout, wait)
        .await
        .map_err(|_| Error::Invalid(format!("Codex {method} timed out")))?
}

pub async fn collect_codex(
    command: &[String],
    environment: Vec<(String, String)>,
) -> Result<UsageSnapshot> {
    let (program, arguments) = command
        .split_first()
        .ok_or_else(|| Error::Invalid("Codex command is empty".into()))?;
    let mut child = Command::new(program)
        .args(arguments)
        .env_clear()
        .envs(environment)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| Error::Invalid("Codex is not installed or cannot start".into()))?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| Error::Invalid("Codex stdin unavailable".into()))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| Error::Invalid("Codex stdout unavailable".into()))?;
    let mut reader = BufReader::new(stdout).lines();
    rpc(
        &mut stdin,
        &mut reader,
        1,
        "initialize",
        json!({"clientInfo": {"name": "waveos-usage", "version": "1"}}),
        Duration::from_secs(8),
    )
    .await?;
    stdin.write_all(b"{\"method\":\"initialized\"}\n").await?;
    stdin.flush().await?;
    let response = rpc(
        &mut stdin,
        &mut reader,
        2,
        "account/rateLimits/read",
        Value::Null,
        Duration::from_secs(3),
    )
    .await?;
    drop(stdin);
    let _ = child.start_kill();
    decode_codex(response.get("rateLimits").unwrap_or(&Value::Null))
}

async fn get_json(base: &str, path: &str, key: &str, provider: &str) -> Result<Value> {
    let client = net::http_client(HTTP_TIMEOUT, net::Redirects::Refuse)?;
    let response = client
        .get(format!("{base}{path}"))
        .bearer_auth(key)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|_| Error::Invalid(format!("{provider} usage request failed")))?;
    let status = response.status().as_u16();
    if !response.status().is_success() {
        return Err(Error::Invalid(match status {
            401 | 403 => format!("{provider} rejected the API key"),
            429 => format!("{provider} rate limited the usage request"),
            _ => format!("{provider} usage returned HTTP {status}"),
        }));
    }
    net::read_json(response, RESPONSE_LIMIT).await
}

fn key_from_env(name: &str, provider: &str) -> Result<String> {
    std::env::var(name)
        .ok()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| {
            Error::Invalid(format!(
                "Set {name} in the WaveOS environment to read {provider} usage"
            ))
        })
}

pub async fn collect_openrouter(base: &str, key: &str) -> Result<UsageSnapshot> {
    let key_info = get_json(base, "/api/v1/key", key, "OpenRouter").await?;
    let data = key_info
        .get("data")
        .filter(|d| d.is_object())
        .ok_or_else(|| Error::Invalid("OpenRouter returned no key data".into()))?;
    let usage = data
        .get("usage")
        .and_then(number)
        .ok_or_else(|| Error::Invalid("OpenRouter returned no usage".into()))?;
    let used = match data.get("limit_reset").and_then(Value::as_str) {
        Some("daily") => data.get("usage_daily").and_then(number),
        Some("weekly") => data.get("usage_weekly").and_then(number),
        Some("monthly") => data.get("usage_monthly").and_then(number),
        _ => None,
    }
    .unwrap_or(usage);
    let mut snapshot = empty("openrouter", "openrouter api");
    snapshot.spend_used_usd = Some(used);
    snapshot.spend_limit_usd = data.get("limit").and_then(number);
    let credits = get_json(base, "/api/v1/credits", key, "OpenRouter").await?;
    let total = credits.pointer("/data/total_credits").and_then(number);
    let spent = credits.pointer("/data/total_usage").and_then(number);
    snapshot.balance_usd = total.zip(spent).map(|(t, s)| t - s);
    Ok(snapshot)
}

pub async fn collect_vercel(base: &str, key: &str) -> Result<UsageSnapshot> {
    let response = get_json(base, "/v1/credits", key, "Vercel AI Gateway").await?;
    let balance = response
        .get("balance")
        .and_then(number)
        .ok_or_else(|| Error::Invalid("Vercel AI Gateway returned no balance".into()))?;
    let mut snapshot = empty("vercel", "vercel ai gateway api");
    snapshot.balance_usd = Some(balance);
    snapshot.spend_used_usd = response.get("total_used").and_then(number);
    Ok(snapshot)
}

pub async fn collect(config: &Config, id: &str) -> Result<UsageSnapshot> {
    let canonical = crate::runtimes::preset(id)
        .map(|p| p.id)
        .ok_or_else(|| Error::NotFound(format!("Unknown runtime: {id}")))?;
    match canonical {
        "codex" => {
            let runtime = config
                .resolve_runtime("codex")
                .ok_or_else(|| Error::NotFound("Unknown runtime: codex".into()))?;
            let launch = wave_acp::Launch {
                env_policy: match runtime.env_policy {
                    crate::config::EnvPolicy::Inherit => wave_acp::EnvPolicy::Inherit,
                    crate::config::EnvPolicy::Filtered => wave_acp::EnvPolicy::Filtered,
                },
                env: &[],
                pass_env: &runtime.pass_env,
                auth_method: None,
            };
            let environment = wave_acp::child_environment(&launch, std::env::vars());
            collect_codex(&["codex".to_owned(), "app-server".to_owned()], environment).await
        }
        "openrouter" => {
            let key = key_from_env("OPENROUTER_API_KEY", "OpenRouter")?;
            collect_openrouter(OPENROUTER_BASE, &key).await
        }
        "vercel" => {
            let key = key_from_env("AI_GATEWAY_API_KEY", "Vercel AI Gateway")?;
            collect_vercel(VERCEL_BASE, &key).await
        }
        _ => Err(Error::Invalid(format!(
            "Usage is not available for {canonical}"
        ))),
    }
}

pub async fn collect_cached(config: &Config, id: &str, refresh: bool) -> Result<UsageSnapshot> {
    let key = crate::runtimes::preset(id).map_or(id, |p| p.id).to_owned();
    let cache = CACHE.get_or_init(Default::default);
    if !refresh
        && let Ok(guard) = cache.lock()
        && let Some((stored, snapshot)) = guard.get(&key)
        && stored.elapsed() < CACHE_TTL
    {
        return Ok(snapshot.clone());
    }
    let snapshot = collect(config, id).await?;
    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, (Instant::now(), snapshot.clone()));
    }
    Ok(snapshot)
}
