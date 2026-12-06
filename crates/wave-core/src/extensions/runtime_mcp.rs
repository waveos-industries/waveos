use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};

const MAX_CONFIG_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
pub struct RuntimeMcpServer {
    pub runtime: String,
    pub name: String,
    pub transport: String,
    pub target: String,
    pub source_path: String,
    pub env_keys: Vec<String>,
}

fn read_limited(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_CONFIG_BYTES {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

fn sanitize_target(raw: &str, is_url: bool) -> String {
    let trimmed = raw.trim();
    if is_url {
        if let Ok(url) = reqwest::Url::parse(trimmed) {
            if let Some(host) = url.host_str() {
                return host.to_owned();
            }
        }
        return "url".into();
    }
    Path::new(trimmed)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(trimmed)
        .to_owned()
}

fn collect_json_servers(
    out: &mut Vec<RuntimeMcpServer>,
    runtime: &str,
    source_path: &Path,
    map: &serde_json::Map<String, Value>,
) {
    let source = source_path.display().to_string();
    for (name, def) in map {
        let Some(obj) = def.as_object() else {
            continue;
        };
        let (transport, target) = if let Some(url) = obj
            .get("url")
            .or_else(|| obj.get("serverUrl"))
            .or_else(|| obj.get("httpUrl"))
            .and_then(Value::as_str)
        {
            ("http".to_owned(), sanitize_target(url, true))
        } else if let Some(cmd) = obj.get("command").and_then(Value::as_str) {
            ("stdio".to_owned(), sanitize_target(cmd, false))
        } else {
            continue;
        };
        let mut env_keys: Vec<String> = obj
            .get("env")
            .and_then(Value::as_object)
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default();
        if let Some(headers) = obj.get("headers").and_then(Value::as_object) {
            for key in headers.keys() {
                env_keys.push(format!("header:{key}"));
            }
        }
        env_keys.sort();
        out.push(RuntimeMcpServer {
            runtime: runtime.to_owned(),
            name: name.clone(),
            transport,
            target,
            source_path: source.clone(),
            env_keys,
        });
    }
}

fn scan_json_file(
    out: &mut Vec<RuntimeMcpServer>,
    runtime: &str,
    path: &Path,
    project_root: Option<&Path>,
) {
    let Some(content) = read_limited(path) else {
        return;
    };
    let Ok(value) = serde_json::from_str::<Value>(&content) else {
        return;
    };
    if let Some(servers) = value.get("mcpServers").and_then(Value::as_object) {
        collect_json_servers(out, runtime, path, servers);
    }
    if let Some(root) = project_root
        && let Some(root_str) = root.to_str()
        && let Some(projects) = value.get("projects").and_then(Value::as_object)
        && let Some(project_cfg) = projects.get(root_str).and_then(Value::as_object)
        && let Some(servers) = project_cfg.get("mcpServers").and_then(Value::as_object)
    {
        collect_json_servers(out, runtime, path, servers);
    }
}

fn scan_codex_toml(out: &mut Vec<RuntimeMcpServer>, path: &Path) {
    let Some(content) = read_limited(path) else {
        return;
    };
    let Ok(doc) = toml::from_str::<toml::Value>(&content) else {
        return;
    };
    let Some(servers) = doc.get("mcp_servers").and_then(toml::Value::as_table) else {
        return;
    };
    let source = path.display().to_string();
    for (name, def) in servers {
        let Some(table) = def.as_table() else {
            continue;
        };
        let (transport, target) = if let Some(url) = table.get("url").and_then(toml::Value::as_str)
        {
            ("http".to_owned(), sanitize_target(url, true))
        } else if let Some(cmd) = table.get("command").and_then(toml::Value::as_str) {
            ("stdio".to_owned(), sanitize_target(cmd, false))
        } else {
            continue;
        };
        let mut env_keys: Vec<String> = table
            .get("env")
            .and_then(toml::Value::as_table)
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default();
        env_keys.sort();
        out.push(RuntimeMcpServer {
            runtime: "Codex".to_owned(),
            name: name.clone(),
            transport,
            target,
            source_path: source.clone(),
            env_keys,
        });
    }
}

pub fn discover(project_root: &Path) -> Vec<RuntimeMcpServer> {
    let mut out = Vec::new();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let canonical_root = project_root.canonicalize().ok();
    let root_ref = canonical_root.as_deref().unwrap_or(project_root);

    scan_json_file(&mut out, "Claude Code", &root_ref.join(".mcp.json"), None);
    scan_json_file(&mut out, "Cursor", &root_ref.join(".cursor/mcp.json"), None);

    if let Some(home) = home {
        scan_json_file(
            &mut out,
            "Claude Code",
            &home.join(".claude.json"),
            Some(root_ref),
        );
        scan_codex_toml(&mut out, &home.join(".codex/config.toml"));
        scan_json_file(&mut out, "Cursor", &home.join(".cursor/mcp.json"), None);
        scan_json_file(
            &mut out,
            "Gemini CLI",
            &home.join(".gemini/settings.json"),
            None,
        );
    }

    out.sort_by(|a, b| a.runtime.cmp(&b.runtime).then_with(|| a.name.cmp(&b.name)));
    out
}
