use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    path::Path,
    process::Stdio,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
};

const STDERR_CAPACITY: usize = 128 * 1024;
const STDERR_REPORT: usize = 2000;
const SENSITIVE_MARKERS: [&str; 9] = [
    "KEY",
    "TOKEN",
    "SECRET",
    "PASSWORD",
    "PASSWD",
    "CREDENTIAL",
    "AUTH",
    "COOKIE",
    "SESSION",
];

const NPX_PREPARE_TIMEOUT: Duration = Duration::from_secs(300);

static NPX_PREPARE_SLOT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

pub fn npx_prepare_args(command: &[String]) -> Option<Vec<String>> {
    let (program, rest) = command.split_first()?;
    let name = Path::new(program).file_name()?.to_str()?;
    if !matches!(name, "npx" | "npx.cmd" | "npx.exe") {
        return None;
    }
    let mut flags = Vec::new();
    let mut package = None;
    for argument in rest {
        if argument.starts_with('-') {
            if matches!(
                argument.as_str(),
                "--no-install" | "--no" | "--yes=false" | "-c" | "--call" | "-p" | "--package"
            ) || argument.starts_with("--package=")
                || argument.starts_with("--call=")
            {
                return None;
            }
            flags.push(argument.clone());
        } else {
            package = Some(argument.clone());
            break;
        }
    }
    let package = package?;
    let mut args = flags;
    args.push(format!("--package={package}"));
    args.push("--call".into());
    args.push("exit 0".into());
    Some(args)
}

async fn prepare_npx(request: &Request<'_>) -> Result<(), Error> {
    let Some(args) = npx_prepare_args(request.command) else {
        return Ok(());
    };
    let _slot = NPX_PREPARE_SLOT
        .acquire()
        .await
        .map_err(|_| Error::Protocol("Adapter preparation is unavailable".into()))?;
    let mut command = Command::new(&request.command[0]);
    command
        .args(args)
        .current_dir(request.cwd)
        .env_clear()
        .envs(child_environment(&request.launch, std::env::vars()))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let child = command
        .spawn()
        .map_err(|error| spawn_error(&request.command[0], error))?;
    let output = tokio::time::timeout(NPX_PREPARE_TIMEOUT, child.wait_with_output())
        .await
        .map_err(|_| Error::Protocol("Adapter preparation timed out".into()))??;
    if output.status.success() {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&output.stderr);
    let tail: String = text
        .trim()
        .chars()
        .rev()
        .take(STDERR_REPORT)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let kind = if text.contains("E404") || text.contains("ETARGET") {
        "adapter package not found"
    } else {
        "adapter preparation failed"
    };
    Err(Error::Protocol(format!("{kind}: {tail}")))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EnvPolicy {
    #[default]
    Inherit,
    Filtered,
}

#[derive(Debug, Clone, Copy)]
pub struct Launch<'a> {
    pub env_policy: EnvPolicy,
    pub env: &'a [(String, String)],
    pub pass_env: &'a [String],
    pub auth_method: Option<&'a str>,
}

impl Launch<'static> {
    pub const INHERIT: Self = Self {
        env_policy: EnvPolicy::Inherit,
        env: &[],
        pass_env: &[],
        auth_method: None,
    };
}

fn is_sensitive(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    SENSITIVE_MARKERS
        .iter()
        .any(|marker| upper.contains(marker))
}

pub fn child_environment(
    launch: &Launch<'_>,
    parent: impl IntoIterator<Item = (String, String)>,
) -> Vec<(String, String)> {
    let mut merged: Vec<(String, String)> = match launch.env_policy {
        EnvPolicy::Inherit => parent.into_iter().collect(),
        EnvPolicy::Filtered => parent
            .into_iter()
            .filter(|(name, _)| {
                !is_sensitive(name) || launch.pass_env.iter().any(|allowed| allowed == name)
            })
            .collect(),
    };
    for (name, value) in launch.env {
        merged.retain(|(existing, _)| existing != name);
        merged.push((name.clone(), value.clone()));
    }
    merged
}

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
    #[error("Agent requires authentication: {0}")]
    AuthRequired(String),
    #[error("The agent could not resume the session: {0}")]
    ResumeFailed(String),
}

fn spawn_error(program: &str, error: std::io::Error) -> Error {
    if error.kind() != std::io::ErrorKind::NotFound {
        return error.into();
    }
    Error::Protocol(format!(
        "Cannot start `{program}`: not found. Install it and make sure it is on PATH"
    ))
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
    pub prefer_read_only: bool,
    pub steer: Option<&'a mut tokio::sync::mpsc::Receiver<SteerCommand>>,
    pub launch: Launch<'a>,
}

const READ_ONLY_MODES: [&str; 4] = ["read-only", "readonly", "plan", "ask"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModeChoice {
    Mode(String),
    ConfigOption { config_id: String, value: String },
}

pub fn choose_read_only_mode(session: &Value) -> Option<ModeChoice> {
    if let Some(modes) = session
        .pointer("/modes/availableModes")
        .and_then(Value::as_array)
    {
        for wanted in READ_ONLY_MODES {
            if let Some(id) = modes
                .iter()
                .filter_map(|m| m.get("id").and_then(Value::as_str))
                .find(|id| id.eq_ignore_ascii_case(wanted))
            {
                return Some(ModeChoice::Mode(id.to_owned()));
            }
        }
    }
    let option = session
        .get("configOptions")
        .and_then(Value::as_array)?
        .iter()
        .find(|o| o.get("category").and_then(Value::as_str) == Some("mode"))?;
    let config_id = option.get("id").and_then(Value::as_str)?;
    let mut values = Vec::new();
    collect_options(
        option.get("options").and_then(Value::as_array)?,
        None,
        &mut values,
    );
    READ_ONLY_MODES.iter().find_map(|wanted| {
        values
            .iter()
            .find(|v| v.id.eq_ignore_ascii_case(wanted))
            .map(|v| ModeChoice::ConfigOption {
                config_id: config_id.to_owned(),
                value: v.id.clone(),
            })
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContextUsage {
    pub used: u64,
    pub size: u64,
}

#[derive(Debug)]
pub enum SteerOutcome {
    Injected,
    Pending,
    Unsupported(String),
}

#[derive(Debug)]
pub struct SteerCommand {
    pub text: String,
    pub reply: tokio::sync::oneshot::Sender<SteerOutcome>,
}

enum Step {
    Message(Value),
    Handled,
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
}

pub struct Response {
    pub output: String,
    pub session_id: String,
    pub resumable: bool,
    pub usage: Option<Usage>,
    pub context: Option<ContextUsage>,
    pub steering: bool,
}

fn parse_usage(response: &Value) -> Option<Usage> {
    let usage = response
        .get("usage")
        .or_else(|| response.pointer("/_meta/usage"))?;
    let read = |names: &[&str]| {
        names
            .iter()
            .find_map(|name| usage.get(*name).and_then(Value::as_u64))
    };
    let input = read(&["inputTokens", "input_tokens"]);
    let output = read(&["outputTokens", "output_tokens"]);
    if input.is_none() && output.is_none() {
        return None;
    }
    Some(Usage {
        input_tokens: input.unwrap_or(0),
        output_tokens: output.unwrap_or(0),
    })
}

struct Client {
    child: Child,
    input: Option<ChildStdin>,
    stderr: Arc<Mutex<VecDeque<u8>>>,
    stderr_reader: Option<tokio::task::JoinHandle<()>>,
    output: BufReader<ChildStdout>,
    sequence: u64,
    text: String,
    limit: usize,
    approved: Vec<String>,
    cwd: std::path::PathBuf,
    updates: Option<tokio::sync::mpsc::Sender<Value>>,
    session_id: Option<String>,
    pending: Vec<u8>,
    context: Option<ContextUsage>,
    steering: bool,
    steer_waiting: std::collections::HashMap<u64, tokio::sync::oneshot::Sender<SteerOutcome>>,
}

fn signal_group(child: &Child, signal: &str) {
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        let _ = std::process::Command::new("/bin/kill")
            .args([signal, "--", &format!("-{pid}")])
            .stderr(Stdio::null())
            .stdout(Stdio::null())
            .status();
    }
    #[cfg(not(unix))]
    let _ = (child, signal);
}

impl Drop for Client {
    fn drop(&mut self) {
        signal_group(&self.child, "-KILL");
        let _ = self.child.start_kill();
    }
}

impl Client {
    async fn send(&mut self, value: &Value) -> Result<(), Error> {
        let input = self
            .input
            .as_mut()
            .ok_or_else(|| Error::Protocol("Agent input is closed".into()))?;
        input
            .write_all(serde_json::to_string(value)?.as_bytes())
            .await?;
        input.write_all(b"\n").await?;
        input.flush().await?;
        Ok(())
    }

    fn stderr_tail(&self) -> String {
        let Ok(buffer) = self.stderr.lock() else {
            return String::new();
        };
        let skip = buffer.len().saturating_sub(STDERR_REPORT);
        let bytes: Vec<u8> = buffer.iter().skip(skip).copied().collect();
        String::from_utf8_lossy(&bytes).trim().to_owned()
    }

    async fn cancel(&mut self) {
        let Some(session_id) = self.session_id.clone() else {
            return;
        };
        let _ = tokio::time::timeout(
            Duration::from_secs(1),
            self.send(&json!({"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":session_id}})),
        )
        .await;
    }

    async fn shutdown(&mut self) {
        self.input = None;
        if tokio::time::timeout(Duration::from_secs(2), self.child.wait())
            .await
            .is_ok()
        {
            return;
        }
        signal_group(&self.child, "-TERM");
        if tokio::time::timeout(Duration::from_secs(3), self.child.wait())
            .await
            .is_ok()
        {
            return;
        }
        signal_group(&self.child, "-KILL");
        let _ = self.child.start_kill();
        let _ = self.child.wait().await;
    }

    async fn line(&mut self) -> Result<Value, Error> {
        loop {
            let buffer = self.output.fill_buf().await?;
            if buffer.is_empty() {
                if let Some(reader) = self.stderr_reader.take() {
                    let _ = tokio::time::timeout(Duration::from_secs(1), reader).await;
                }
                let tail = self.stderr_tail();
                return Err(Error::Protocol(if tail.is_empty() {
                    "Agent closed stdout".into()
                } else {
                    format!("Agent closed stdout: {tail}")
                }));
            }
            let end = buffer.iter().position(|b| *b == b'\n');
            let count = end.map_or(buffer.len(), |n| n + 1);
            if self.pending.len() + count > 2_000_000 {
                return Err(Error::Protocol("Message exceeds 2 MB".into()));
            }
            self.pending.extend_from_slice(&buffer[..count]);
            self.output.consume(count);
            if end.is_some() {
                let bytes = std::mem::take(&mut self.pending);
                return Ok(serde_json::from_slice(&bytes)?);
            }
        }
    }

    async fn dispatch_steer(&mut self, command: SteerCommand) -> Result<(), Error> {
        let Some(session_id) = self.session_id.clone().filter(|_| self.steering) else {
            let _ = command.reply.send(SteerOutcome::Unsupported(
                "The agent does not advertise steering".into(),
            ));
            return Ok(());
        };
        self.sequence += 1;
        let id = self.sequence;
        self.steer_waiting.insert(id, command.reply);
        self.send(&json!({
            "jsonrpc":"2.0",
            "id":id,
            "method":"_session/steering",
            "params":{
                "sessionId":session_id,
                "prompt":[{"type":"text","text":command.text}],
                "_meta":{"steering":{"idleBehavior":"promptRequired"}}
            }
        }))
        .await
    }

    fn resolve_steer(&mut self, id: u64, message: &Value) {
        let Some(reply) = self.steer_waiting.remove(&id) else {
            return;
        };
        let outcome = if message.get("error").is_some() {
            SteerOutcome::Unsupported("The agent rejected the steering request".into())
        } else {
            match message.pointer("/result/outcome").and_then(Value::as_str) {
                Some("injected") => SteerOutcome::Injected,
                Some("pending_injection") => SteerOutcome::Pending,
                Some(other) => SteerOutcome::Unsupported(format!("Steering outcome: {other}")),
                None => SteerOutcome::Unsupported("Steering response has no outcome".into()),
            }
        };
        let _ = reply.send(outcome);
    }

    async fn call(&mut self, method: &str, params: Value) -> Result<Value, Error> {
        self.call_with(method, params, None).await
    }

    async fn call_with(
        &mut self,
        method: &str,
        params: Value,
        mut steer: Option<&mut tokio::sync::mpsc::Receiver<SteerCommand>>,
    ) -> Result<Value, Error> {
        self.sequence += 1;
        let id = self.sequence;
        self.send(&json!({"jsonrpc":"2.0", "id":id, "method":method, "params":params}))
            .await?;
        loop {
            let step = match steer.as_mut() {
                Some(receiver) => tokio::select! {
                    line = self.line() => Step::Message(line?),
                    command = receiver.recv() => match command {
                        Some(command) => {
                            self.dispatch_steer(command).await?;
                            Step::Handled
                        }
                        None => Step::Closed,
                    },
                },
                None => Step::Message(self.line().await?),
            };
            let message = match step {
                Step::Message(message) => message,
                Step::Handled => continue,
                Step::Closed => {
                    steer = None;
                    continue;
                }
            };
            if message.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
                return Err(Error::Protocol("Invalid JSON-RPC version".into()));
            }
            if message.get("method").is_some() {
                self.handle(message).await?;
            } else if let Some(waiting) = message
                .get("id")
                .and_then(Value::as_u64)
                .filter(|candidate| self.steer_waiting.contains_key(candidate))
            {
                self.resolve_steer(waiting, &message);
            } else if message.get("id") == Some(&json!(id)) {
                if let Some(error) = message.get("error") {
                    let text = error
                        .get("message")
                        .and_then(Value::as_str)
                        .map_or_else(|| "null".to_owned(), str::to_owned);
                    if error.get("code").and_then(Value::as_i64) == Some(-32000) {
                        return Err(Error::AuthRequired(text));
                    }
                    return Err(Error::Protocol(text));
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
            if message
                .pointer("/params/update/sessionUpdate")
                .and_then(Value::as_str)
                == Some("usage_update")
                && let (Some(used), Some(size)) = (
                    message
                        .pointer("/params/update/used")
                        .and_then(Value::as_u64),
                    message
                        .pointer("/params/update/size")
                        .and_then(Value::as_u64),
                )
            {
                self.context = Some(ContextUsage { used, size });
            }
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelOption {
    pub id: String,
    pub name: String,
    pub current: bool,
}

fn collect_options(options: &[Value], current: Option<&str>, into: &mut Vec<ModelOption>) {
    for option in options {
        if let Some(nested) = option.get("options").and_then(Value::as_array) {
            collect_options(nested, current, into);
            continue;
        }
        let Some(id) = option.get("value").and_then(Value::as_str) else {
            continue;
        };
        into.push(ModelOption {
            id: id.to_owned(),
            name: option
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or(id)
                .to_owned(),
            current: current == Some(id),
        });
    }
}

pub fn parse_models(session: &Value) -> Vec<ModelOption> {
    let mut models = Vec::new();
    if let Some(option) = session
        .get("configOptions")
        .and_then(Value::as_array)
        .and_then(|options| {
            options
                .iter()
                .find(|o| o.get("category").and_then(Value::as_str) == Some("model"))
        })
    {
        let current = option.get("currentValue").and_then(Value::as_str);
        if let Some(options) = option.get("options").and_then(Value::as_array) {
            collect_options(options, current, &mut models);
        }
    }
    if models.is_empty()
        && let Some(state) = session.get("models")
    {
        let current = state.get("currentModelId").and_then(Value::as_str);
        for entry in state
            .get("availableModels")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(id) = entry.get("modelId").and_then(Value::as_str) else {
                continue;
            };
            models.push(ModelOption {
                id: id.to_owned(),
                name: entry
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(id)
                    .to_owned(),
                current: current == Some(id),
            });
        }
    }
    models
}

pub async fn discover_models(request: Request<'_>) -> Result<Vec<ModelOption>, Error> {
    prepare_npx(&request).await?;
    let deadline = tokio::time::Instant::now() + request.timeout;
    let mut connection = tokio::time::timeout_at(deadline, connect(&request))
        .await
        .map_err(|_| Error::Timeout)??;
    let result = tokio::time::timeout_at(deadline, open_session(&mut connection, &request, None))
        .await
        .map_err(|_| Error::Timeout)
        .and_then(|opened| opened)
        .map(|(_, session)| parse_models(&session));
    connection.client.shutdown().await;
    result
}

pub async fn run(request: Request<'_>) -> Result<Response, Error> {
    execute(request, None, None).await
}

pub async fn run_with_updates(
    request: Request<'_>,
    updates: tokio::sync::mpsc::Sender<Value>,
) -> Result<Response, Error> {
    execute(request, Some(updates), None).await
}

pub async fn resume(request: Request<'_>, session_id: &str) -> Result<Response, Error> {
    execute(request, None, Some(Attach::Load(session_id))).await
}

pub async fn fork_with_updates(
    request: Request<'_>,
    session_id: &str,
    updates: tokio::sync::mpsc::Sender<Value>,
) -> Result<Response, Error> {
    execute(request, Some(updates), Some(Attach::Fork(session_id))).await
}

#[derive(Clone, Copy)]
enum Attach<'a> {
    Load(&'a str),
    Fork(&'a str),
}

pub async fn resume_with_updates(
    request: Request<'_>,
    session_id: &str,
    updates: tokio::sync::mpsc::Sender<Value>,
) -> Result<Response, Error> {
    execute(request, Some(updates), Some(Attach::Load(session_id))).await
}

struct Connection {
    client: Client,
    resumable: bool,
    forkable: bool,
    auth_methods: Vec<String>,
}

async fn authenticate(
    connection: &mut Connection,
    request: &Request<'_>,
    error: Error,
) -> Result<(), Error> {
    let Some(method) = request.launch.auth_method else {
        return Err(error);
    };
    if !connection.auth_methods.iter().any(|id| id == method) {
        return Err(Error::Protocol(format!(
            "Agent does not advertise authentication method {method}"
        )));
    }
    connection
        .client
        .call("authenticate", json!({"methodId":method}))
        .await
        .map(|_| ())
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
        .env_clear()
        .envs(child_environment(&request.launch, std::env::vars()))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    let mut child = command
        .spawn()
        .map_err(|error| spawn_error(program, error))?;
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
    let stderr = Arc::new(Mutex::new(VecDeque::new()));
    let stderr_reader = child.stderr.take().map(|mut pipe| {
        let sink = Arc::clone(&stderr);
        tokio::spawn(async move {
            let mut chunk = [0u8; 4096];
            while let Ok(count) = pipe.read(&mut chunk).await {
                if count == 0 {
                    break;
                }
                let Ok(mut buffer) = sink.lock() else { break };
                buffer.extend(&chunk[..count]);
                let excess = buffer.len().saturating_sub(STDERR_CAPACITY);
                buffer.drain(..excess);
            }
        })
    });
    let mut client = Client {
        child,
        input: Some(input),
        stderr,
        stderr_reader,
        output,
        sequence: 0,
        text: String::new(),
        limit: request.output_limit,
        approved: request.approved_tools.to_vec(),
        cwd: request.cwd.canonicalize()?,
        updates: None,
        session_id: None,
        pending: Vec::new(),
        context: None,
        steering: false,
        steer_waiting: std::collections::HashMap::new(),
    };
    let initialized = client.call("initialize", json!({"protocolVersion":1,"clientCapabilities":{},"clientInfo":{"name":"waveos","version":env!("CARGO_PKG_VERSION")}})).await?;
    if initialized.get("protocolVersion").and_then(Value::as_u64) != Some(1) {
        return Err(Error::Protocol("Agent did not negotiate ACP v1".into()));
    }
    let resumable = initialized
        .pointer("/agentCapabilities/loadSession")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let forkable = initialized
        .pointer("/agentCapabilities/sessionCapabilities/fork")
        .is_some_and(|value| !value.is_null() && value != &Value::Bool(false));
    let auth_methods = initialized
        .get("authMethods")
        .and_then(Value::as_array)
        .map(|methods| {
            methods
                .iter()
                .filter_map(|m| m.get("id").and_then(Value::as_str).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    client.steering = initialized
        .pointer("/_meta/steering/supported")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Ok(Connection {
        client,
        resumable,
        forkable,
        auth_methods,
    })
}

async fn open_session(
    connection: &mut Connection,
    request: &Request<'_>,
    resume: Option<Attach<'_>>,
) -> Result<(String, Value), Error> {
    let mcp_servers: Vec<Value> = request
        .mcp_servers
        .iter()
        .map(McpServer::to_acp_json)
        .collect();
    let mut parameters = json!({"cwd":request.cwd,"mcpServers":mcp_servers});
    let Some(previous) = resume else {
        let session = match connection
            .client
            .call("session/new", parameters.clone())
            .await
        {
            Err(error @ Error::AuthRequired(_)) => {
                authenticate(connection, request, error).await?;
                connection.client.call("session/new", parameters).await?
            }
            other => other?,
        };
        let session_id = session
            .get("sessionId")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::Protocol("Missing sessionId".into()))?
            .to_owned();
        return Ok((session_id, session));
    };
    if let Attach::Fork(source) = previous {
        if !connection.forkable {
            return Err(Error::ResumeUnsupported);
        }
        parameters["sessionId"] = json!(source);
        let forked = match connection
            .client
            .call("session/fork", parameters.clone())
            .await
        {
            Err(error @ Error::AuthRequired(_)) => {
                authenticate(connection, request, error).await?;
                connection.client.call("session/fork", parameters).await
            }
            other => other,
        };
        let session = forked.map_err(|error| match error {
            Error::Protocol(message) => Error::ResumeFailed(message),
            other => other,
        })?;
        let new_id = session
            .get("sessionId")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::ResumeFailed("Missing sessionId in fork result".into()))?
            .to_owned();
        connection.client.text.clear();
        return Ok((new_id, session));
    }
    let Attach::Load(previous) = previous else {
        return Err(Error::ResumeUnsupported);
    };
    if !connection.resumable {
        return Err(Error::ResumeUnsupported);
    }
    parameters["sessionId"] = json!(previous);
    let loaded = match connection
        .client
        .call("session/load", parameters.clone())
        .await
    {
        Err(error @ Error::AuthRequired(_)) => {
            authenticate(connection, request, error).await?;
            connection.client.call("session/load", parameters).await
        }
        other => other,
    };
    let session = loaded.map_err(|error| match error {
        Error::Protocol(message) => Error::ResumeFailed(message),
        other => other,
    })?;
    connection.client.text.clear();
    Ok((previous.to_owned(), session))
}

async fn execute(
    mut request: Request<'_>,
    updates: Option<tokio::sync::mpsc::Sender<Value>>,
    resume: Option<Attach<'_>>,
) -> Result<Response, Error> {
    prepare_npx(&request).await?;
    let deadline = tokio::time::Instant::now() + request.timeout;
    let mut connection = tokio::time::timeout_at(deadline, connect(&request))
        .await
        .map_err(|_| Error::Timeout)??;
    let result = tokio::time::timeout_at(
        deadline,
        converse(&mut connection, &mut request, updates, resume),
    )
    .await;
    let result = match result {
        Ok(result) => result,
        Err(_) => {
            connection.client.cancel().await;
            Err(Error::Timeout)
        }
    };
    connection.client.shutdown().await;
    result
}

async fn converse(
    connection: &mut Connection,
    request: &mut Request<'_>,
    updates: Option<tokio::sync::mpsc::Sender<Value>>,
    resume: Option<Attach<'_>>,
) -> Result<Response, Error> {
    let (session_id, session) = open_session(connection, request, resume).await?;
    connection.client.session_id = Some(session_id.clone());
    connection.client.updates = updates;
    let resumable = connection.resumable;
    let client = &mut connection.client;
    if request.prefer_read_only {
        match choose_read_only_mode(&session) {
            Some(ModeChoice::Mode(mode_id)) => {
                client
                    .call(
                        "session/set_mode",
                        json!({"sessionId":session_id,"modeId":mode_id}),
                    )
                    .await?;
            }
            Some(ModeChoice::ConfigOption { config_id, value }) => {
                client
                    .call(
                        "session/set_config_option",
                        json!({"sessionId":session_id,"configId":config_id,"value":value}),
                    )
                    .await?;
            }
            None => {}
        }
    }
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
        .call_with(
            "session/prompt",
            json!({"sessionId":session_id,"prompt":[{"type":"text","text":request.prompt}]}),
            request.steer.as_deref_mut(),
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
        usage: parse_usage(&response),
        context: client.context,
        steering: client.steering,
    })
}
