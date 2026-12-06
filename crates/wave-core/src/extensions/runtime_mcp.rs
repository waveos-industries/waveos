use serde::Serialize;
use serde_json::Value;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

const MAX_CONFIG_BYTES: u64 = 8 * 1024 * 1024;
const MAX_PLUGIN_SCAN_FILES: usize = 128;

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
        if let Ok(url) = reqwest::Url::parse(trimmed)
            && let Some(host) = url.host_str()
        {
            return host.to_owned();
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
    prefix: Option<&str>,
) {
    let source = source_path.display().to_string();
    for (raw_name, def) in map {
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
        } else if let Some(cmd_arr) = obj.get("command").and_then(Value::as_array)
            && let Some(first) = cmd_arr.first().and_then(Value::as_str)
        {
            ("stdio".to_owned(), sanitize_target(first, false))
        } else {
            continue;
        };
        let mut env_keys: Vec<String> = obj
            .get("env")
            .or_else(|| obj.get("environment"))
            .and_then(Value::as_object)
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default();
        if let Some(headers) = obj.get("headers").and_then(Value::as_object) {
            for key in headers.keys() {
                env_keys.push(format!("header:{key}"));
            }
        }
        env_keys.sort();
        let name = match prefix {
            Some(p) => format!("{p}:{raw_name}"),
            None => raw_name.clone(),
        };
        out.push(RuntimeMcpServer {
            runtime: runtime.to_owned(),
            name,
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
    prefix: Option<&str>,
) {
    let Some(content) = read_limited(path) else {
        return;
    };
    let Ok(value) = serde_json::from_str::<Value>(&content) else {
        return;
    };
    if let Some(servers) = value
        .get("mcpServers")
        .or_else(|| value.get("mcp"))
        .and_then(Value::as_object)
    {
        collect_json_servers(out, runtime, path, servers, prefix);
    } else if prefix.is_some()
        && let Some(root_obj) = value.as_object()
    {
        collect_json_servers(out, runtime, path, root_obj, prefix);
    }
    if let Some(root) = project_root
        && let Some(root_str) = root.to_str()
        && let Some(projects) = value.get("projects").and_then(Value::as_object)
        && let Some(project_cfg) = projects.get(root_str).and_then(Value::as_object)
        && let Some(servers) = project_cfg.get("mcpServers").and_then(Value::as_object)
    {
        collect_json_servers(out, runtime, path, servers, prefix);
    }
}

fn scan_plugin_cache(out: &mut Vec<RuntimeMcpServer>, runtime: &str, cache_root: &Path) {
    if !cache_root.is_dir() {
        return;
    }
    let mut queue = vec![(cache_root.to_path_buf(), 0_usize)];
    let mut visited = 0_usize;
    while let Some((dir, depth)) = queue.pop() {
        if depth > 4 || visited >= MAX_PLUGIN_SCAN_FILES {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if path.is_dir() {
                if !name_str.starts_with('.') || name_str == ".claude-plugin" {
                    queue.push((path, depth + 1));
                }
            } else if matches!(name_str.as_ref(), ".mcp.json" | "plugin.json") {
                visited += 1;
                let plugin_label = dir
                    .file_name()
                    .and_then(|s| s.to_str())
                    .filter(|s| *s != ".claude-plugin")
                    .or_else(|| {
                        dir.parent()
                            .and_then(|p| p.file_name())
                            .and_then(|s| s.to_str())
                    })
                    .unwrap_or("plugin");
                scan_json_file(
                    out,
                    runtime,
                    &path,
                    None,
                    Some(&format!("plugin:{plugin_label}")),
                );
            }
        }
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

    scan_json_file(
        &mut out,
        "Claude Code",
        &root_ref.join(".mcp.json"),
        None,
        None,
    );
    scan_json_file(
        &mut out,
        "Cursor",
        &root_ref.join(".cursor/mcp.json"),
        None,
        None,
    );

    if let Some(home) = home {
        scan_json_file(
            &mut out,
            "Claude Code",
            &home.join(".claude.json"),
            Some(root_ref),
            None,
        );
        scan_plugin_cache(&mut out, "Claude Code", &home.join(".claude/plugins/cache"));
        scan_codex_toml(&mut out, &home.join(".codex/config.toml"));
        scan_plugin_cache(&mut out, "Codex", &home.join(".codex/plugins/cache"));
        scan_json_file(
            &mut out,
            "Cursor",
            &home.join(".cursor/mcp.json"),
            None,
            None,
        );
        scan_json_file(
            &mut out,
            "Gemini CLI",
            &home.join(".gemini/settings.json"),
            None,
            None,
        );
        scan_json_file(
            &mut out,
            "Antigravity",
            &home.join(".gemini/antigravity/mcp_config.json"),
            None,
            None,
        );
        scan_json_file(
            &mut out,
            "OpenCode",
            &home.join(".config/opencode/opencode.json"),
            None,
            None,
        );
        scan_json_file(
            &mut out,
            "GitHub Copilot CLI",
            &home.join(".copilot/mcp-config.json"),
            None,
            None,
        );
    }

    let mut seen = BTreeSet::new();
    out.retain(|s| seen.insert((s.runtime.clone(), s.name.clone(), s.source_path.clone())));
    out.sort_by(|a, b| a.runtime.cmp(&b.runtime).then_with(|| a.name.cmp(&b.name)));
    out
}
