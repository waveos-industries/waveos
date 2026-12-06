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

#[derive(Debug)]
enum ResolvedTransport {
    Stdio {
        command: Vec<String>,
        env_keys: Vec<String>,
    },
    Http {
        url: String,
    },
}

fn sanitize_slug(raw: &str) -> String {
    let mut slug = String::from("mcp-");
    let mut prev_dash = true;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash {
            slug.push('-');
            prev_dash = true;
        }
    }
    let trimmed = slug.trim_end_matches('-').to_owned();
    if trimmed == "mcp" || trimmed.is_empty() {
        "mcp-imported".to_owned()
    } else if trimmed.len() > 48 {
        trimmed[..48].trim_end_matches('-').to_owned()
    } else {
        trimmed
    }
}

fn extract_json_transport(obj: &serde_json::Map<String, Value>) -> Option<ResolvedTransport> {
    if let Some(url) = obj
        .get("url")
        .or_else(|| obj.get("serverUrl"))
        .or_else(|| obj.get("httpUrl"))
        .and_then(Value::as_str)
    {
        return Some(ResolvedTransport::Http {
            url: url.trim().to_owned(),
        });
    }
    let mut command = Vec::new();
    if let Some(cmd) = obj.get("command").and_then(Value::as_str) {
        command.push(cmd.to_owned());
        if let Some(args) = obj.get("args").and_then(Value::as_array) {
            for arg in args {
                if let Some(s) = arg.as_str() {
                    command.push(s.to_owned());
                }
            }
        }
    } else if let Some(arr) = obj.get("command").and_then(Value::as_array) {
        for item in arr {
            if let Some(s) = item.as_str() {
                command.push(s.to_owned());
            }
        }
    }
    if command.is_empty() {
        return None;
    }
    let env_keys: Vec<String> = obj
        .get("env")
        .or_else(|| obj.get("environment"))
        .and_then(Value::as_object)
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    Some(ResolvedTransport::Stdio { command, env_keys })
}

fn lookup_raw_transport(
    project_root: &Path,
    source_path: &Path,
    name: &str,
) -> Option<ResolvedTransport> {
    let content = read_limited(source_path)?;
    let raw_key = name.rsplit(':').next().unwrap_or(name);
    if source_path.extension().and_then(|s| s.to_str()) == Some("toml") {
        let doc = toml::from_str::<toml::Value>(&content).ok()?;
        let servers = doc.get("mcp_servers")?.as_table()?;
        let table = servers.get(raw_key)?.as_table()?;
        if let Some(url) = table.get("url").and_then(toml::Value::as_str) {
            return Some(ResolvedTransport::Http {
                url: url.trim().to_owned(),
            });
        }
        let mut command = vec![table.get("command")?.as_str()?.to_owned()];
        if let Some(args) = table.get("args").and_then(toml::Value::as_array) {
            for arg in args {
                if let Some(s) = arg.as_str() {
                    command.push(s.to_owned());
                }
            }
        }
        let env_keys: Vec<String> = table
            .get("env")
            .and_then(toml::Value::as_table)
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default();
        return Some(ResolvedTransport::Stdio { command, env_keys });
    }
    let value = serde_json::from_str::<Value>(&content).ok()?;
    if let Some(obj) = value
        .get("mcpServers")
        .or_else(|| value.get("mcp"))
        .and_then(Value::as_object)
        .and_then(|m| m.get(raw_key))
        .and_then(Value::as_object)
    {
        return extract_json_transport(obj);
    }
    if let Some(root_str) = project_root
        .canonicalize()
        .ok()
        .and_then(|p| p.to_str().map(ToOwned::to_owned))
        && let Some(obj) = value
            .get("projects")
            .and_then(Value::as_object)
            .and_then(|p| p.get(&root_str))
            .and_then(Value::as_object)
            .and_then(|p| p.get("mcpServers"))
            .and_then(Value::as_object)
            .and_then(|m| m.get(raw_key))
            .and_then(Value::as_object)
    {
        return extract_json_transport(obj);
    }
    value
        .as_object()
        .and_then(|m| m.get(raw_key))
        .and_then(Value::as_object)
        .and_then(extract_json_transport)
}

pub fn export_extension_dir(
    project_root: &Path,
    runtime: &str,
    name: &str,
    source_path: &str,
) -> crate::Result<(String, PathBuf)> {
    let found = discover(project_root)
        .into_iter()
        .find(|s| s.runtime == runtime && s.name == name && s.source_path == source_path)
        .ok_or_else(|| {
            crate::Error::NotFound("Servidor MCP não encontrado no inventário".into())
        })?;
    let transport = lookup_raw_transport(project_root, Path::new(&found.source_path), &found.name)
        .ok_or_else(|| {
            crate::Error::Invalid("Definição do servidor MCP não suportada para importação".into())
        })?;
    let slug = sanitize_slug(&found.name);
    let mut doc = toml::map::Map::new();
    doc.insert("schema_version".into(), toml::Value::Integer(1));
    doc.insert("name".into(), toml::Value::String(slug.clone()));
    doc.insert("version".into(), toml::Value::String("0.1.0".into()));
    doc.insert(
        "description".into(),
        toml::Value::String(format!("Importado de {} ({})", found.runtime, found.name)),
    );

    let mut server = toml::map::Map::new();
    server.insert("name".into(), toml::Value::String(slug.clone()));
    let mut inputs = Vec::new();
    match transport {
        ResolvedTransport::Stdio { command, env_keys } => {
            server.insert("transport".into(), toml::Value::String("stdio".into()));
            server.insert(
                "command".into(),
                toml::Value::Array(command.into_iter().map(toml::Value::String).collect()),
            );
            let mut env_table = toml::map::Map::new();
            for key in env_keys {
                if super::manifest::validate_env_name(&key).is_ok() {
                    let input_id = key.to_ascii_lowercase().replace('_', "-");
                    if crate::store::validate_id(&input_id).is_ok() {
                        env_table.insert(
                            key.clone(),
                            toml::Value::String(format!("${{input:{input_id}}}")),
                        );
                        let mut inp = toml::map::Map::new();
                        inp.insert("id".into(), toml::Value::String(input_id));
                        inp.insert("label".into(), toml::Value::String(key.clone()));
                        inp.insert("kind".into(), toml::Value::String("secret".into()));
                        inp.insert("required".into(), toml::Value::Boolean(false));
                        inp.insert("default_env".into(), toml::Value::String(key));
                        inputs.push(toml::Value::Table(inp));
                    }
                }
            }
            if !env_table.is_empty() {
                server.insert("env".into(), toml::Value::Table(env_table));
            }
        }
        ResolvedTransport::Http { url } => {
            server.insert("transport".into(), toml::Value::String("http".into()));
            server.insert("url".into(), toml::Value::String(url));
        }
    }
    if !inputs.is_empty() {
        doc.insert("inputs".into(), toml::Value::Array(inputs));
    }
    doc.insert(
        "mcp_servers".into(),
        toml::Value::Array(vec![toml::Value::Table(server)]),
    );

    let text = toml::to_string_pretty(&toml::Value::Table(doc))
        .map_err(|e| crate::Error::Invalid(e.to_string()))?;
    let dir = project_root
        .canonicalize()?
        .join(".waveos/imported-mcp")
        .join(&slug);
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join(super::wave_format::FILE_NAME), text)?;
    Ok((slug, dir))
}
