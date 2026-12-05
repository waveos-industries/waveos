use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("ACP protocol: {0}")]
    Protocol(String),
    #[error("ACP timed out")]
    Timeout,
    #[error("Tool approval required: {hash} ({title})")]
    Permission { hash: String, title: String },
    #[error("This agent does not support resuming a session")]
    ResumeUnsupported,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpServer {
    Stdio {
        name: String,
        command: String,
        args: Vec<String>,
        env: Vec<(String, String)>,
    },
    Http {
        name: String,
        url: String,
        headers: Vec<(String, String)>,
    },
}

impl McpServer {
    fn to_acp_json(&self) -> Value {
        match self {
            Self::Stdio {
                name,
                command,
                args,
                env,
            } => json!({
                "name": name,
                "command": command,
                "args": args,
                "env": env.iter().map(|(k, v)| json!({"name": k, "value": v})).collect::<Vec<_>>(),
            }),
            Self::Http { name, url, headers } => json!({
                "type": "http",
                "name": name,
                "url": url,
                "headers": headers.iter().map(|(k, v)| json!({"name": k, "value": v})).collect::<Vec<_>>(),
            }),
        }
    }
}

pub struct Request<'a> {
    pub command: &'a [String],
    pub cwd: &'a Path,
    pub prompt: &'a str,
    pub model: &'a str,
    pub approved_tools: &'a [String],
    pub mcp_servers: &'a [McpServer],
    pub timeout: Duration,
    pub output_limit: usize,
}

pub struct Response {
    pub output: String,
    pub session_id: String,
    pub resumable: bool,
}

struct Client {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    sequence: u64,
    text: String,
    limit: usize,
    approved: Vec<String>,
    cwd: std::path::PathBuf,
    updates: Option<tokio::sync::mpsc::Sender<Value>>,
}

impl Drop for Client {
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

impl Client {
    async fn send(&mut self, value: &Value) -> Result<(), Error> {
        self.input
            .write_all(serde_json::to_string(value)?.as_bytes())
            .await?;
        self.input.write_all(b"\n").await?;
        self.input.flush().await?;
        Ok(())
    }

    async fn line(&mut self) -> Result<Value, Error> {
        let mut bytes = Vec::new();
        loop {
            let buffer = self.output.fill_buf().await?;
            if buffer.is_empty() {
                return Err(Error::Protocol("Agent closed stdout".into()));
            }
            let end = buffer.iter().position(|b| *b == b'\n');
            let count = end.map_or(buffer.len(), |n| n + 1);
            if bytes.len() + count > 2_000_000 {
                return Err(Error::Protocol("Message exceeds 2 MB".into()));
            }
            bytes.extend_from_slice(&buffer[..count]);
            self.output.consume(count);
            if end.is_some() {
                break;
            }
        }
        Ok(serde_json::from_slice(&bytes)?)
    }

    async fn call(&mut self, method: &str, params: Value) -> Result<Value, Error> {
        self.sequence += 1;
        let id = self.sequence;
        self.send(&json!({"jsonrpc":"2.0", "id":id, "method":method, "params":params}))
            .await?;
        loop {
            let message = self.line().await?;
            if message.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
                return Err(Error::Protocol("Invalid JSON-RPC version".into()));
            }
            if message.get("method").is_some() {
                self.handle(message).await?;
            } else if message.get("id") == Some(&json!(id)) {
                if let Some(error) = message.get("error") {
                    return Err(Error::Protocol(format!(
                        "{}",
                        error.get("message").unwrap_or(&Value::Null)
                    )));
                }
                return message
                    .get("result")
                    .cloned()
                    .ok_or_else(|| Error::Protocol("Response has no result".into()));
            }
        }
    }

    async fn handle(&mut self, message: Value) -> Result<(), Error> {
        let method = message
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if method == "session/update" {
            if let Some(sender) = &self.updates {
                let update = message
                    .pointer("/params/update")
                    .cloned()
                    .unwrap_or(Value::Null);
                sender
                    .send(update)
                    .await
                    .map_err(|_| Error::Protocol("Activity receiver closed".into()))?;
            }
            if message
                .pointer("/params/update/sessionUpdate")
                .and_then(Value::as_str)
                == Some("agent_message_chunk")
                && let Some(text) = message
                    .pointer("/params/update/content/text")
                    .and_then(Value::as_str)
            {
                self.text.push_str(text);
                if self.text.len() > self.limit {
                    let mut start = self.text.len() - self.limit;
                    while !self.text.is_char_boundary(start) {
                        start += 1;
                    }
                    self.text.drain(..start);
                }
            }
            return Ok(());
        }
        if let Some(id) = message.get("id") {
            if method == "session/request_permission" {
                let tool = message
                    .pointer("/params/toolCall")
                    .cloned()
                    .unwrap_or(Value::Null);
                let mut action = tool.clone();
                if let Some(object) = action.as_object_mut() {
                    object.remove("toolCallId");
                    object.remove("status");
                }
                let hash = format!(
                    "{:x}",
                    Sha256::digest(serde_json::to_vec(
                        &json!({"cwd":self.cwd,"action":action})
                    )?)
                );
                let option = message
                    .pointer("/params/options")
                    .and_then(Value::as_array)
                    .and_then(|options| {
                        options
                            .iter()
                            .find(|o| o.get("kind").and_then(Value::as_str) == Some("allow_once"))
                    })
                    .and_then(|o| o.get("optionId"));
                if let (Some(index), Some(option)) =
                    (self.approved.iter().position(|v| v == &hash), option)
                {
                    self.approved.remove(index);
                    self.send(&json!({"jsonrpc":"2.0","id":id,"result":{"outcome":{"outcome":"selected","optionId":option}}})).await?;
                } else {
                    self.send(&json!({"jsonrpc":"2.0","id":id,"result":{"outcome":{"outcome":"cancelled"}}})).await?;
                    return Err(Error::Permission {
                        hash,
                        title: tool
                            .get("title")
                            .and_then(Value::as_str)
                            .unwrap_or("tool")
                            .chars()
                            .take(200)
                            .collect(),
                    });
                }
            } else {
                self.send(&json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Client capability not supported"}})).await?;
            }
        }
        Ok(())
    }
}

pub async fn run(request: Request<'_>) -> Result<Response, Error> {
    tokio::time::timeout(request.timeout, execute(request, None, None))
        .await
        .map_err(|_| Error::Timeout)?
}

pub async fn run_with_updates(
    request: Request<'_>,
    updates: tokio::sync::mpsc::Sender<Value>,
) -> Result<Response, Error> {
    tokio::time::timeout(request.timeout, execute(request, Some(updates), None))
        .await
        .map_err(|_| Error::Timeout)?
}

pub async fn resume(request: Request<'_>, session_id: &str) -> Result<Response, Error> {
    tokio::time::timeout(request.timeout, execute(request, None, Some(session_id)))
        .await
        .map_err(|_| Error::Timeout)?
}

struct Connection {
    client: Client,
    resumable: bool,
}

async fn connect(request: &Request<'_>) -> Result<Connection, Error> {
    let (program, arguments) = request
        .command
        .split_first()
        .ok_or_else(|| Error::Protocol("Configure an ACP command for this tier".into()))?;
    let mut command = Command::new(program);
    command
        .args(arguments)
        .current_dir(request.cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    let mut child = command.spawn()?;
    let input = child
        .stdin
        .take()
        .ok_or_else(|| Error::Protocol("Missing stdin".into()))?;
    let output = BufReader::new(
        child
            .stdout
            .take()
            .ok_or_else(|| Error::Protocol("Missing stdout".into()))?,
    );
    let mut client = Client {
        child,
        input,
        output,
        sequence: 0,
        text: String::new(),
        limit: request.output_limit,
        approved: request.approved_tools.to_vec(),
        cwd: request.cwd.canonicalize()?,
        updates: None,
    };
    let initialized = client.call("initialize", json!({"protocolVersion":1,"clientCapabilities":{},"clientInfo":{"name":"waveos","version":env!("CARGO_PKG_VERSION")}})).await?;
    if initialized.get("protocolVersion").and_then(Value::as_u64) != Some(1) {
        return Err(Error::Protocol("Agent did not negotiate ACP v1".into()));
    }
    let resumable = initialized
        .pointer("/agentCapabilities/loadSession")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Ok(Connection { client, resumable })
}

async fn open_session(
    connection: &mut Connection,
    request: &Request<'_>,
    resume: Option<&str>,
) -> Result<(String, Value), Error> {
    let mcp_servers: Vec<Value> = request
        .mcp_servers
        .iter()
        .map(McpServer::to_acp_json)
        .collect();
    let mut parameters = json!({"cwd":request.cwd,"mcpServers":mcp_servers});
    let Some(previous) = resume else {
        let session = connection.client.call("session/new", parameters).await?;
        let session_id = session
            .get("sessionId")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::Protocol("Missing sessionId".into()))?
            .to_owned();
        return Ok((session_id, session));
    };
    if !connection.resumable {
        return Err(Error::ResumeUnsupported);
    }
    parameters["sessionId"] = json!(previous);
    let session = connection.client.call("session/load", parameters).await?;
    connection.client.text.clear();
    Ok((previous.to_owned(), session))
}

async fn execute(
    request: Request<'_>,
    updates: Option<tokio::sync::mpsc::Sender<Value>>,
    resume: Option<&str>,
) -> Result<Response, Error> {
    let mut connection = connect(&request).await?;
    let (session_id, session) = open_session(&mut connection, &request, resume).await?;
    connection.client.updates = updates;
    let resumable = connection.resumable;
    let client = &mut connection.client;
    if !request.model.is_empty() {
        let option = session
            .get("configOptions")
            .and_then(Value::as_array)
            .and_then(|options| {
                options
                    .iter()
                    .find(|o| o.get("category").and_then(Value::as_str) == Some("model"))
            })
            .and_then(|o| o.get("id"))
            .cloned();
        if let Some(option) = option {
            client
                .call(
                    "session/set_config_option",
                    json!({"sessionId":session_id,"configId":option,"value":request.model}),
                )
                .await?;
        } else if session.get("models").is_some() {
            client
                .call(
                    "session/set_model",
                    json!({"sessionId":session_id,"modelId":request.model}),
                )
                .await?;
        } else {
            return Err(Error::Protocol(
                "Agent does not advertise model selection; leave name empty to use its default"
                    .into(),
            ));
        }
    }
    let response = client
        .call(
            "session/prompt",
            json!({"sessionId":session_id,"prompt":[{"type":"text","text":request.prompt}]}),
        )
        .await?;
    if response.get("stopReason").and_then(Value::as_str) != Some("end_turn") {
        return Err(Error::Protocol(format!(
            "Agent stopped before completion: {}",
            response.get("stopReason").unwrap_or(&Value::Null)
        )));
    }
    Ok(Response {
        output: std::mem::take(&mut client.text),
        session_id,
        resumable,
    })
}
