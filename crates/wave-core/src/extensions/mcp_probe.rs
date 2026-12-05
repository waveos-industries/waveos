use super::{
    resolve::{ResolvedProfile, resolve_extension_for_profile},
    secrets::SecretStore,
};
use crate::{Error, Result, store::Store};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
};
use wave_acp::McpServer;

const MCP_PROTOCOL_VERSION: &str = "2025-03-26";
const MAX_LINE_BYTES: usize = 2_000_000;
const MAX_STDERR_BYTES: usize = 1024;
const MAX_MCP_HTTP_RESPONSE_BYTES: usize = 2_000_000;
const SAFE_ENV_KEYS: [&str; 8] = [
    "PATH",
    "HOME",
    "USER",
    "TMPDIR",
    "LANG",
    "LC_ALL",
    "DOCKER_HOST",
    "DOCKER_CONFIG",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpToolInfo {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpServerProbe {
    pub name: String,
    pub ok: bool,
    pub protocol_version: Option<String>,
    pub server_name: Option<String>,
    pub tools: Vec<McpToolInfo>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionProbeResult {
    pub extension: String,
    pub ok: bool,
    pub servers: Vec<McpServerProbe>,
}

pub async fn probe_extension(
    store: &Store,
    name: &str,
    profile_id: &str,
    secrets: &SecretStore,
    timeout: Duration,
) -> Result<ExtensionProbeResult> {
    let resolved = resolve_extension_for_profile(store, name, profile_id, secrets).await?;
    let mut servers = Vec::with_capacity(resolved.mcp_servers.len());
    for server in &resolved.mcp_servers {
        servers.push(probe_one(server, &resolved, timeout).await);
    }
    let ok = !servers.is_empty() && servers.iter().all(|s| s.ok);
    Ok(ExtensionProbeResult {
        extension: name.to_owned(),
        ok,
        servers,
    })
}

pub async fn probe_server(
    store: &Store,
    extension: &str,
    server: &str,
    profile_id: &str,
    secrets: &SecretStore,
    timeout: Duration,
) -> Result<McpServerProbe> {
    let resolved = resolve_extension_for_profile(store, extension, profile_id, secrets).await?;
    let runtime_name = format!("{extension}-{server}");
    let found = resolved
        .mcp_servers
        .iter()
        .find(|candidate| match candidate {
            McpServer::Stdio { name, .. } | McpServer::Http { name, .. } => *name == runtime_name,
        })
        .ok_or_else(|| Error::Invalid(format!("Unknown MCP server: {extension}/{server}")))?;
    Ok(probe_one(found, &resolved, timeout).await)
}

async fn probe_one(
    server: &McpServer,
    resolved: &ResolvedProfile,
    timeout: Duration,
) -> McpServerProbe {
    match server {
        McpServer::Stdio {
            name,
            command,
            args,
            env,
        } => probe_stdio(name, command, args, env, resolved, timeout).await,
        McpServer::Http { name, url, headers } => {
            probe_http(name, url, headers, resolved, timeout).await
        }
    }
}

struct StdioGuard {
    child: Child,
}

impl Drop for StdioGuard {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Some(pid) = self.child.id() {
            let _ = std::process::Command::new("/bin/kill")
                .args(["-KILL", "--", &format!("-{pid}")])
                .stderr(Stdio::null())
                .stdout(Stdio::null())
                .status();
        }
        let _ = self.child.start_kill();
    }
}

async fn probe_stdio(
    name: &str,
    program: &str,
    args: &[String],
    env: &[(String, String)],
    resolved: &ResolvedProfile,
    timeout: Duration,
) -> McpServerProbe {
    let mut command = Command::new(program);
    command
        .args(args)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for key in SAFE_ENV_KEYS {
        if let Ok(value) = std::env::var(key) {
            command.env(key, value);
        }
    }
    for (key, value) in env {
        command.env(key, value);
    }
    #[cfg(unix)]
    command.process_group(0);

    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            return failed_probe(name, resolved.redact_text(&error.to_string()));
        }
    };
    let Some(mut stdin) = child.stdin.take() else {
        return failed_probe(name, "MCP server process missing stdin".into());
    };
    let Some(stdout) = child.stdout.take() else {
        return failed_probe(name, "MCP server process missing stdout".into());
    };
    let mut stderr = child.stderr.take();
    let _guard = StdioGuard { child };
    let mut reader = BufReader::new(stdout);

    let outcome = tokio::time::timeout(timeout, run_stdio_handshake(&mut stdin, &mut reader)).await;
    match outcome {
        Ok(Ok((protocol_version, server_name, tools))) => McpServerProbe {
            name: name.to_owned(),
            ok: true,
            protocol_version,
            server_name,
            tools,
            error: None,
        },
        Ok(Err(error)) => {
            let detail = match stderr.as_mut() {
                Some(pipe) => {
                    let mut buf = vec![0u8; MAX_STDERR_BYTES];
                    let extra =
                        match tokio::time::timeout(Duration::from_millis(200), pipe.read(&mut buf))
                            .await
                        {
                            Ok(Ok(n)) if n > 0 => {
                                String::from_utf8_lossy(&buf[..n]).trim().to_owned()
                            }
                            _ => String::new(),
                        };
                    if extra.is_empty() {
                        error.to_string()
                    } else {
                        format!("{error}: {extra}")
                    }
                }
                None => error.to_string(),
            };
            failed_probe(name, resolved.redact_text(&detail))
        }
        Err(_) => failed_probe(
            name,
            format!("MCP handshake timed out after {}s", timeout.as_secs()),
        ),
    }
}

async fn run_stdio_handshake(
    stdin: &mut ChildStdin,
    reader: &mut BufReader<ChildStdout>,
) -> Result<(Option<String>, Option<String>, Vec<McpToolInfo>)> {
    send_json_line(
        stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": MCP_PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": {
                    "name": "waveos",
                    "version": env!("CARGO_PKG_VERSION"),
                },
            },
        }),
    )
    .await?;
    let init = read_response_for_id(reader, 1).await?;
    let (protocol_version, server_name) = extract_init_info(&init);

    send_json_line(
        stdin,
        &json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized",
        }),
    )
    .await?;

    send_json_line(
        stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list",
            "params": {},
        }),
    )
    .await?;
    let list = read_response_for_id(reader, 2).await?;
    let tools = extract_tools(&list);
    Ok((protocol_version, server_name, tools))
}

async fn send_json_line(stdin: &mut ChildStdin, value: &Value) -> Result<()> {
    let bytes = serde_json::to_vec(value)?;
    stdin.write_all(&bytes).await?;
    stdin.write_all(b"\n").await?;
    stdin.flush().await?;
    Ok(())
}

async fn read_response_for_id(reader: &mut BufReader<ChildStdout>, id: u64) -> Result<Value> {
    loop {
        let mut bytes = Vec::new();
        loop {
            let buffer = reader.fill_buf().await?;
            if buffer.is_empty() {
                return Err(Error::Invalid("MCP server closed stdout".into()));
            }
            let end = buffer.iter().position(|b| *b == b'\n');
            let count = end.map_or(buffer.len(), |n| n + 1);
            if bytes.len() + count > MAX_LINE_BYTES {
                return Err(Error::Invalid("MCP response exceeds 2 MB".into()));
            }
            bytes.extend_from_slice(&buffer[..count]);
            reader.consume(count);
            if end.is_some() {
                break;
            }
        }
        let trimmed = String::from_utf8_lossy(&bytes);
        let line = trimmed.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if message.get("id") == Some(&json!(id)) {
            return unwrap_jsonrpc_result(&message);
        }
    }
}

async fn probe_http(
    name: &str,
    url: &str,
    headers: &[(String, String)],
    resolved: &ResolvedProfile,
    timeout: Duration,
) -> McpServerProbe {
    match run_http_handshake(url, headers, timeout).await {
        Ok((protocol_version, server_name, tools)) => McpServerProbe {
            name: name.to_owned(),
            ok: true,
            protocol_version,
            server_name,
            tools,
            error: None,
        },
        Err(error) => failed_probe(name, resolved.redact_text(&error.to_string())),
    }
}

async fn run_http_handshake(
    url: &str,
    headers: &[(String, String)],
    timeout: Duration,
) -> Result<(Option<String>, Option<String>, Vec<McpToolInfo>)> {
    let client = crate::net::http_client(timeout, crate::net::Redirects::SameOrigin)?;
    let init_payload = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": {
                "name": "waveos",
                "version": env!("CARGO_PKG_VERSION"),
            },
        },
    });
    let (init_value, session_id) =
        post_mcp_http(&client, url, headers, None, &init_payload).await?;
    let init = unwrap_jsonrpc_result(&init_value)?;
    let (protocol_version, server_name) = extract_init_info(&init);

    notify_mcp_http(
        &client,
        url,
        headers,
        session_id.as_deref(),
        &json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
    )
    .await?;

    let (list_value, _) = post_mcp_http(
        &client,
        url,
        headers,
        session_id.as_deref(),
        &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}}),
    )
    .await?;
    let list = unwrap_jsonrpc_result(&list_value)?;
    let tools = extract_tools(&list);
    Ok((protocol_version, server_name, tools))
}

async fn notify_mcp_http(
    client: &reqwest::Client,
    url: &str,
    headers: &[(String, String)],
    session_id: Option<&str>,
    body: &Value,
) -> Result<()> {
    let mut req = client
        .post(url)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .json(body);
    if let Some(session) = session_id {
        req = req.header("Mcp-Session-Id", session);
    }
    for (key, value) in headers {
        req = req.header(key, value);
    }
    let response = req
        .send()
        .await
        .map_err(|error| Error::Invalid(format!("MCP HTTP notification failed: {error}")))?;
    let status = response.status();
    if !status.is_success() {
        return Err(Error::Invalid(format!(
            "MCP server rejected the initialized notification with HTTP {}",
            status.as_u16()
        )));
    }
    crate::net::read_limited(response, MAX_MCP_HTTP_RESPONSE_BYTES).await?;
    Ok(())
}

async fn post_mcp_http(
    client: &reqwest::Client,
    url: &str,
    headers: &[(String, String)],
    session_id: Option<&str>,
    body: &Value,
) -> Result<(Value, Option<String>)> {
    let mut req = client
        .post(url)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .json(body);
    if let Some(session) = session_id {
        req = req.header("Mcp-Session-Id", session);
    }
    for (key, value) in headers {
        req = req.header(key, value);
    }
    let response = req
        .send()
        .await
        .map_err(|error| Error::Invalid(format!("MCP HTTP request failed: {error}")))?;
    let status = response.status();
    let new_session = response
        .headers()
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let bytes = crate::net::read_limited(response, MAX_MCP_HTTP_RESPONSE_BYTES)
        .await
        .map_err(|error| Error::Invalid(format!("Failed reading MCP HTTP response: {error}")))?;
    let text = String::from_utf8_lossy(&bytes);
    if !status.is_success() {
        return Err(Error::Invalid(format!(
            "MCP server returned HTTP {}",
            status.as_u16()
        )));
    }
    if text.trim().is_empty() {
        return Ok((Value::Null, new_session));
    }
    if let Ok(value) = serde_json::from_str::<Value>(&text) {
        return Ok((value, new_session));
    }
    for line in text.lines() {
        if let Some(data) = line.strip_prefix("data:") {
            let trimmed = data.trim();
            if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
                return Ok((value, new_session));
            }
        }
    }
    Err(Error::Invalid(
        "Invalid JSON-RPC response from MCP HTTP server".into(),
    ))
}

fn unwrap_jsonrpc_result(message: &Value) -> Result<Value> {
    if let Some(error) = message.get("error") {
        let msg = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("MCP server error");
        return Err(Error::Invalid(msg.to_owned()));
    }
    message
        .get("result")
        .cloned()
        .ok_or_else(|| Error::Invalid("MCP response missing result".into()))
}

fn extract_init_info(result: &Value) -> (Option<String>, Option<String>) {
    let protocol_version = result
        .get("protocolVersion")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let server_name = result
        .pointer("/serverInfo/name")
        .and_then(Value::as_str)
        .map(str::to_owned);
    (protocol_version, server_name)
}

fn extract_tools(result: &Value) -> Vec<McpToolInfo> {
    result
        .get("tools")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let name = item.get("name").and_then(Value::as_str)?;
                    let description = item
                        .get("description")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    Some(McpToolInfo {
                        name: name.to_owned(),
                        description: description.to_owned(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn failed_probe(name: &str, error: String) -> McpServerProbe {
    McpServerProbe {
        name: name.to_owned(),
        ok: false,
        protocol_version: None,
        server_name: None,
        tools: Vec::new(),
        error: Some(error),
    }
}
