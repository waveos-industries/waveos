use crate::{
    Result,
    config::Config,
    domain::{Priority, Task},
    security::{constant_time_eq, random_token},
    store::Store,
};
use serde_json::{Value, json};
use std::path::PathBuf;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    sync::oneshot,
};

const MAX_REQUEST_BYTES: usize = 512 * 1024;

pub struct HostedMcp {
    server: wave_acp::McpServer,
    shutdown: Option<oneshot::Sender<()>>,
}

impl Drop for HostedMcp {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
    }
}

impl HostedMcp {
    pub async fn start(root: PathBuf, store: Store, task_id: String) -> Result<Self> {
        let token = random_token()?;
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
        let port = listener.local_addr()?.port();
        let url = format!("http://127.0.0.1:{port}/mcp");
        let (tx, mut rx) = oneshot::channel();
        let expected_auth = format!("Bearer {token}");
        let server = wave_acp::McpServer::Http {
            name: "waveos".to_owned(),
            url,
            headers: vec![("Authorization".to_owned(), expected_auth.clone())],
        };
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut rx => break,
                    accepted = listener.accept() => {
                        let Ok((stream, _)) = accepted else { break; };
                        let root = root.clone();
                        let store = store.clone();
                        let task_id = task_id.clone();
                        let auth = expected_auth.clone();
                        tokio::spawn(async move {
                            let _ = handle_connection(stream, root, store, task_id, auth).await;
                        });
                    }
                }
            }
        });
        Ok(Self {
            server,
            shutdown: Some(tx),
        })
    }

    pub fn mcp_server(&self) -> wave_acp::McpServer {
        self.server.clone()
    }
}

async fn write_http(stream: &mut TcpStream, status: &str, body: &str) -> std::io::Result<()> {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(response.as_bytes()).await?;
    stream.flush().await
}

async fn handle_connection(
    stream: TcpStream,
    root: PathBuf,
    store: Store,
    active_task_id: String,
    expected_auth: String,
) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).await? == 0 {
        return Ok(());
    }
    let mut content_length: usize = 0;
    let mut auth_header = String::new();
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).await?;
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((name, val)) = line.split_once(':') {
            let lower = name.trim().to_ascii_lowercase();
            let val = val.trim();
            if lower == "content-length" {
                content_length = val.parse().unwrap_or(0);
            } else if lower == "authorization" {
                auth_header = val.to_owned();
            }
        }
    }
    if !constant_time_eq(auth_header.as_bytes(), expected_auth.as_bytes()) {
        return write_http(
            &mut reader.into_inner(),
            "401 Unauthorized",
            r#"{"error":"unauthorized"}"#,
        )
        .await;
    }
    if content_length > MAX_REQUEST_BYTES {
        return write_http(
            &mut reader.into_inner(),
            "413 Payload Too Large",
            r#"{"error":"too_large"}"#,
        )
        .await;
    }
    let mut body = vec![0_u8; content_length];
    if content_length > 0 {
        reader.read_exact(&mut body).await?;
    }
    let mut stream = reader.into_inner();
    let Ok(req) = serde_json::from_slice::<Value>(&body) else {
        return write_http(
            &mut stream,
            "400 Bad Request",
            r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}"#,
        )
        .await;
    };
    let id = req.get("id").cloned();
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

    if id.is_none() {
        return write_http(&mut stream, "202 Accepted", "{}").await;
    }

    let reply = match dispatch(method, &params, &root, &store, &active_task_id).await {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err((code, message)) => {
            json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
        }
    };
    write_http(&mut stream, "200 OK", &reply.to_string()).await
}

fn tool_definitions() -> Value {
    json!({
        "tools": [
            {
                "name": "wave__task_list",
                "description": "List active and recent WaveOS tasks in the current project",
                "inputSchema": {
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                }
            },
            {
                "name": "wave__task_get",
                "description": "Get details and recent events for a specific WaveOS task",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "id": { "type": "string" }
                    },
                    "required": ["id"],
                    "additionalProperties": false
                }
            },
            {
                "name": "wave__task_create",
                "description": "Create a new Planned follow-up task in the current WaveOS project",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "title": { "type": "string" },
                        "prompt": { "type": "string" },
                        "verify": { "type": "array", "items": { "type": "string" } },
                        "priority": { "type": "string", "enum": ["low", "medium", "high", "urgent"] }
                    },
                    "required": ["title", "verify"],
                    "additionalProperties": false
                }
            },
            {
                "name": "wave__project_info",
                "description": "Return current WaveOS project name, root path, and active task ID",
                "inputSchema": {
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                }
            }
        ]
    })
}

fn tool_text(value: Value) -> Value {
    json!({
        "content": [
            {
                "type": "text",
                "text": serde_json::to_string_pretty(&value).unwrap_or_else(|_| value.to_string())
            }
        ]
    })
}

async fn dispatch(
    method: &str,
    params: &Value,
    root: &std::path::Path,
    store: &Store,
    active_task_id: &str,
) -> std::result::Result<Value, (i64, String)> {
    match method {
        "initialize" => Ok(json!({
            "protocolVersion": "2024-11-05",
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "waveos", "version": env!("CARGO_PKG_VERSION") }
        })),
        "tools/list" => Ok(tool_definitions()),
        "tools/call" => {
            let name = params
                .get("name")
                .and_then(Value::as_str)
                .ok_or((-32602, "Missing tool name".to_owned()))?;
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            call_tool(name, &args, root, store, active_task_id).await
        }
        _ => Err((-32601, format!("Method not found: {method}"))),
    }
}

async fn call_tool(
    name: &str,
    args: &Value,
    root: &std::path::Path,
    store: &Store,
    active_task_id: &str,
) -> std::result::Result<Value, (i64, String)> {
    match name {
        "wave__task_list" => {
            let tasks = store.list().await.map_err(|e| (-32000, e.to_string()))?;
            let rows: Vec<Value> = tasks
                .into_iter()
                .filter(|t| !t.archived)
                .map(|t| {
                    json!({
                        "id": t.id,
                        "title": t.title,
                        "state": t.state,
                        "priority": t.priority,
                        "dependencies": t.dependencies,
                        "attempts": t.attempts,
                    })
                })
                .collect();
            Ok(tool_text(json!({ "tasks": rows })))
        }
        "wave__task_get" => {
            let id = args
                .get("id")
                .and_then(Value::as_str)
                .ok_or((-32602, "Missing task id".to_owned()))?;
            let task = store.get(id).await.map_err(|e| (-32000, e.to_string()))?;
            let events = store
                .events(id)
                .await
                .map_err(|e| (-32000, e.to_string()))?;
            let tail: Vec<Value> = events.into_iter().rev().take(20).rev().collect();
            Ok(tool_text(json!({ "task": task, "recent_events": tail })))
        }
        "wave__task_create" => {
            let title = args
                .get("title")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or((-32602, "Missing title".to_owned()))?;
            let verify: Vec<String> = args
                .get("verify")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(ToOwned::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            if verify.is_empty() {
                return Err((
                    -32602,
                    "verify must be a non-empty array of arguments".to_owned(),
                ));
            }
            let config = Config::load(root).map_err(|e| (-32000, e.to_string()))?;
            let existing = store.list().await.map_err(|e| (-32000, e.to_string()))?;
            let max_n = existing
                .iter()
                .filter_map(|t| t.id.rsplit('-').next())
                .filter_map(|s| s.parse::<u64>().ok())
                .max()
                .unwrap_or(0);
            let id = format!("WAVE-{}", max_n + 1);
            let mut task = Task::new(
                id,
                title.to_owned(),
                config.policy.cost_ceiling_micros,
                config.policy.token_budget,
            );
            if let Some(prompt) = args.get("prompt").and_then(Value::as_str)
                && !prompt.trim().is_empty()
            {
                task.prompt = prompt.to_owned();
            }
            task.verify = verify;
            if let Some(p) = args.get("priority").and_then(Value::as_str) {
                task.priority = match p {
                    "low" => Priority::Low,
                    "high" => Priority::High,
                    "urgent" => Priority::Urgent,
                    _ => Priority::Medium,
                };
            }
            store
                .insert(&task)
                .await
                .map_err(|e| (-32000, e.to_string()))?;
            Ok(tool_text(json!({ "created": task })))
        }
        "wave__project_info" => {
            let name = root
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("project");
            Ok(tool_text(json!({
                "name": name,
                "path": root.display().to_string(),
                "active_task_id": active_task_id,
            })))
        }
        _ => Err((-32601, format!("Unknown tool: {name}"))),
    }
}
