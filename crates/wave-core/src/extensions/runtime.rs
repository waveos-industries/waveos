use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
};

pub const PROTOCOL_VERSION: &str = "1";
pub const MAX_RESTART_FAILURES: u32 = 5;
const MAX_LINE_BYTES: usize = 2_000_000;
const SAFE_ENV_KEYS: [&str; 6] = ["PATH", "HOME", "USER", "TMPDIR", "LANG", "LC_ALL"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubprocessSpec {
    pub name: String,
    pub version: String,
    pub source_tier: String,
    pub command: Vec<String>,
    pub cwd: PathBuf,
    pub env: BTreeMap<String, String>,
    pub secret_env: BTreeMap<String, String>,
    pub provides: Vec<String>,
    pub granted_permissions: Vec<String>,
    pub timeout: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InitializeResult {
    #[serde(default)]
    pub accepted_capabilities: Vec<String>,
    #[serde(default)]
    pub implemented_methods: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolDefinition {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub input_schema: Value,
}

pub struct HostApi {
    granted: BTreeSet<String>,
}

impl HostApi {
    pub fn new(granted_permissions: &[String]) -> Self {
        Self {
            granted: granted_permissions.iter().cloned().collect(),
        }
    }

    pub fn dispatch(
        &self,
        method: &str,
        _params: &Value,
    ) -> std::result::Result<Value, (i64, String)> {
        if !self.granted.contains(method) {
            return Err((-32001, format!("Host API permission denied: {method}")));
        }
        match method {
            "observe/health" => Ok(json!({"ok": true, "version": env!("CARGO_PKG_VERSION")})),
            _ => Err((-32601, format!("Host API method not implemented: {method}"))),
        }
    }
}

pub struct ExtensionProcess {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    sequence: u64,
    host_api: HostApi,
    timeout: Duration,
    pub initialized: InitializeResult,
}

impl Drop for ExtensionProcess {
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

impl ExtensionProcess {
    pub async fn spawn(spec: &SubprocessSpec) -> Result<Self> {
        let (program, args) = spec
            .command
            .split_first()
            .ok_or_else(|| Error::Invalid("Subprocess command cannot be empty".into()))?;
        let mut command = Command::new(program);
        command
            .args(args)
            .current_dir(&spec.cwd)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        for key in SAFE_ENV_KEYS {
            if let Ok(value) = std::env::var(key) {
                command.env(key, value);
            }
        }
        for (key, value) in &spec.env {
            command.env(key, value);
        }
        for (key, env_name) in &spec.secret_env {
            if let Ok(value) = std::env::var(env_name) {
                command.env(key, value);
            }
        }
        #[cfg(unix)]
        command.process_group(0);

        let mut child = command.spawn()?;
        let input = child
            .stdin
            .take()
            .ok_or_else(|| Error::Invalid("Extension subprocess missing stdin".into()))?;
        let output = BufReader::new(
            child
                .stdout
                .take()
                .ok_or_else(|| Error::Invalid("Extension subprocess missing stdout".into()))?,
        );
        let mut process = Self {
            child,
            input,
            output,
            sequence: 0,
            host_api: HostApi::new(&spec.granted_permissions),
            timeout: spec.timeout,
            initialized: InitializeResult {
                accepted_capabilities: Vec::new(),
                implemented_methods: Vec::new(),
            },
        };
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let result = process
            .call(
                "initialize",
                json!({
                    "protocol_version": PROTOCOL_VERSION,
                    "session_nonce": format!("{nonce}"),
                    "extension": {
                        "name": spec.name,
                        "version": spec.version,
                        "source_tier": spec.source_tier,
                    },
                    "capabilities": {
                        "provides": spec.provides,
                        "granted_permissions": spec.granted_permissions,
                    },
                }),
            )
            .await?;
        process.initialized = serde_json::from_value(result)?;
        Ok(process)
    }

    pub async fn provide_tools(&mut self) -> Result<Vec<ToolDefinition>> {
        let value = self.call("provide_tools", json!({})).await?;
        if let Some(tools) = value.get("tools") {
            Ok(serde_json::from_value(tools.clone())?)
        } else {
            Ok(serde_json::from_value(value)?)
        }
    }

    pub async fn call_tool(&mut self, name: &str, arguments: Value) -> Result<Value> {
        self.call("tools/call", json!({"name": name, "arguments": arguments}))
            .await
    }

    pub async fn health(&mut self) -> Result<Value> {
        self.call("health", json!({})).await
    }

    pub async fn shutdown(mut self) -> Result<()> {
        let _ = self.call("shutdown", json!({})).await;
        let _ = self.child.start_kill();
        Ok(())
    }

    pub async fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        let timeout = self.timeout;
        tokio::time::timeout(timeout, self.call_inner(method, params))
            .await
            .map_err(|_| Error::Invalid(format!("Extension method {method} timed out")))?
    }

    async fn call_inner(&mut self, method: &str, params: Value) -> Result<Value> {
        self.sequence += 1;
        let id = self.sequence;
        self.send(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        }))
        .await?;
        loop {
            let message = self.read_line().await?;
            if message.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
                return Err(Error::Invalid(
                    "Invalid JSON-RPC version from extension".into(),
                ));
            }
            if let Some(incoming_method) = message.get("method").and_then(Value::as_str) {
                if let Some(request_id) = message.get("id") {
                    let params = message.get("params").cloned().unwrap_or(Value::Null);
                    match self.host_api.dispatch(incoming_method, &params) {
                        Ok(result) => {
                            self.send(
                                &json!({"jsonrpc": "2.0", "id": request_id, "result": result}),
                            )
                            .await?;
                        }
                        Err((code, msg)) => {
                            self.send(&json!({
                                "jsonrpc": "2.0",
                                "id": request_id,
                                "error": {"code": code, "message": msg},
                            }))
                            .await?;
                        }
                    }
                }
                continue;
            }
            if message.get("id") == Some(&json!(id)) {
                if let Some(error) = message.get("error") {
                    let msg = error
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("Extension error");
                    return Err(Error::Invalid(format!("Extension {method} failed: {msg}")));
                }
                return message
                    .get("result")
                    .cloned()
                    .ok_or_else(|| Error::Invalid("Extension response missing result".into()));
            }
        }
    }

    async fn send(&mut self, value: &Value) -> Result<()> {
        let bytes = serde_json::to_vec(value)?;
        self.input.write_all(&bytes).await?;
        self.input.write_all(b"\n").await?;
        self.input.flush().await?;
        Ok(())
    }

    async fn read_line(&mut self) -> Result<Value> {
        let mut bytes = Vec::new();
        loop {
            let buffer = self.output.fill_buf().await?;
            if buffer.is_empty() {
                return Err(Error::Invalid("Extension subprocess closed stdout".into()));
            }
            let end = buffer.iter().position(|b| *b == b'\n');
            let count = end.map_or(buffer.len(), |n| n + 1);
            if bytes.len() + count > MAX_LINE_BYTES {
                return Err(Error::Invalid("Extension message exceeds 2 MB".into()));
            }
            bytes.extend_from_slice(&buffer[..count]);
            self.output.consume(count);
            if end.is_some() {
                break;
            }
        }
        Ok(serde_json::from_slice(&bytes)?)
    }
}

pub struct Supervisor {
    spec: SubprocessSpec,
    failures: u32,
}

impl Supervisor {
    pub fn new(spec: SubprocessSpec) -> Self {
        Self { spec, failures: 0 }
    }

    pub fn failures(&self) -> u32 {
        self.failures
    }

    pub async fn start(&mut self) -> Result<ExtensionProcess> {
        if self.failures >= MAX_RESTART_FAILURES {
            return Err(Error::Invalid(format!(
                "Extension {} exceeded maximum restart failures ({MAX_RESTART_FAILURES})",
                self.spec.name
            )));
        }
        match ExtensionProcess::spawn(&self.spec).await {
            Ok(process) => {
                self.failures = 0;
                Ok(process)
            }
            Err(error) => {
                self.failures += 1;
                Err(error)
            }
        }
    }

    pub fn working_dir(&self) -> &Path {
        &self.spec.cwd
    }
}
