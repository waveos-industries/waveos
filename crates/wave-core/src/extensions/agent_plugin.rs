use super::manifest::{
    Diagnostic, Format, InputKind, InputSpec, MAX_SKILLS, Manifest, McpServer, Skill, Transport,
    validate_env_name,
};
use crate::{Error, Result, store::validate_id};
use serde_json::{Map, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

pub const CANDIDATES: [&str; 4] = [
    ".claude-plugin/plugin.json",
    "plugin.json",
    ".codex-plugin/plugin.json",
    ".cursor-plugin/plugin.json",
];
const IGNORED: [&str; 2] = ["agents", "hooks"];
const ROOT_VARIABLE: &str = "CLAUDE_PLUGIN_ROOT";
const MAX_DOCUMENT_BYTES: u64 = 1_000_000;

pub fn locate(root: &Path) -> Option<PathBuf> {
    CANDIDATES
        .iter()
        .map(|candidate| root.join(candidate))
        .find(|path| path.is_file())
}

struct Builder {
    root: PathBuf,
    inputs: BTreeMap<String, InputSpec>,
    diagnostics: Vec<Diagnostic>,
}

impl Builder {
    fn note(&mut self, component: &str, message: impl Into<String>) {
        self.diagnostics.push(Diagnostic {
            component: component.into(),
            message: message.into(),
        });
    }

    fn translate(&mut self, component: &str, value: &str) -> String {
        let mut output = String::new();
        let mut rest = value;
        while let Some(start) = rest.find("${") {
            output.push_str(&rest[..start]);
            let after = &rest[start + 2..];
            let Some(end) = after.find('}') else {
                output.push_str(&rest[start..]);
                return output;
            };
            let name = &after[..end];
            let configured = name
                .strip_prefix("user_config.")
                .filter(|key| self.inputs.contains_key(*key));
            if let Some(key) = configured {
                output.push_str(&format!("{{input:{key}}}"));
            } else if name == ROOT_VARIABLE {
                output.push_str("{root}");
            } else if validate_env_name(name).is_ok() {
                self.inputs
                    .entry(name.to_owned())
                    .or_insert_with(|| InputSpec {
                        id: name.to_owned(),
                        label: name.to_owned(),
                        kind: InputKind::Secret,
                        required: false,
                        default_env: Some(name.to_owned()),
                    });
                output.push_str(&format!("{{input:{name}}}"));
            } else {
                self.note(
                    component,
                    format!("Unsupported expansion kept literal: ${{{name}}}"),
                );
                output.push_str(&rest[start..start + 2 + end + 1]);
            }
            rest = &after[end + 1..];
        }
        output.push_str(rest);
        output
    }

    fn user_config(&mut self, document: &Map<String, Value>) {
        let Some(Value::Object(fields)) = document.get("userConfig") else {
            return;
        };
        for (key, field) in fields {
            if validate_id(key).is_err() {
                self.note(
                    "userConfig",
                    format!("Field {key} has an invalid name; skipped"),
                );
                continue;
            }
            let flag = |name: &str| field.get(name).and_then(Value::as_bool) == Some(true);
            let kind = if flag("sensitive") {
                InputKind::Secret
            } else if field.get("type").and_then(Value::as_str) == Some("boolean") {
                InputKind::Boolean
            } else {
                InputKind::String
            };
            let label = field.get("title").and_then(Value::as_str).unwrap_or(key);
            self.inputs.insert(
                key.clone(),
                InputSpec {
                    id: key.clone(),
                    label: label.to_owned(),
                    kind,
                    required: flag("required"),
                    default_env: None,
                },
            );
        }
    }

    fn strings(
        &mut self,
        component: &str,
        object: Option<&Value>,
    ) -> Result<BTreeMap<String, String>> {
        let Some(value) = object else {
            return Ok(BTreeMap::new());
        };
        let map = value
            .as_object()
            .ok_or_else(|| Error::Invalid(format!("{component} must be an object")))?;
        let mut output = BTreeMap::new();
        for (key, value) in map {
            let text = value
                .as_str()
                .ok_or_else(|| Error::Invalid(format!("{component}.{key} must be a string")))?;
            output.insert(key.clone(), self.translate(component, text));
        }
        Ok(output)
    }

    fn server(&mut self, name: &str, entry: &Value) -> Result<Option<McpServer>> {
        let component = format!("mcpServers.{name}");
        let object = entry
            .as_object()
            .ok_or_else(|| Error::Invalid(format!("{component} must be an object")))?;
        if validate_id(name).is_err() {
            self.note(&component, "Server name is not a valid identifier; skipped");
            return Ok(None);
        }
        let kind = object.get("type").and_then(Value::as_str).unwrap_or("");
        if let Some(program) = object.get("command").and_then(Value::as_str) {
            let mut command = vec![self.translate(&component, program)];
            if let Some(arguments) = object.get("args") {
                let list = arguments
                    .as_array()
                    .ok_or_else(|| Error::Invalid(format!("{component}.args must be an array")))?;
                for argument in list {
                    let text = argument.as_str().ok_or_else(|| {
                        Error::Invalid(format!("{component}.args must contain strings"))
                    })?;
                    command.push(self.translate(&component, text));
                }
            }
            let env = self.strings(&component, object.get("env"))?;
            return Ok(Some(McpServer {
                name: name.to_owned(),
                transport: Transport::Stdio { command, env },
                auth: None,
            }));
        }
        if let Some(url) = object.get("url").and_then(Value::as_str) {
            if kind == "sse" {
                self.note(&component, "SSE transport is not supported; skipped");
                return Ok(None);
            }
            let url = self.translate(&component, url);
            let headers = self.strings(&component, object.get("headers"))?;
            return Ok(Some(McpServer {
                name: name.to_owned(),
                transport: Transport::Http { url, headers },
                auth: None,
            }));
        }
        self.note(&component, "Server has neither command nor url; skipped");
        Ok(None)
    }

    fn servers(&mut self, document: &Map<String, Value>) -> Result<Vec<McpServer>> {
        let mut servers = Vec::new();
        let declared = match document.get("mcpServers") {
            None => None,
            Some(Value::String(path)) => Some(self.read_servers_file(path)?),
            Some(value @ Value::Object(_)) => Some(value.clone()),
            Some(_) => {
                return Err(Error::Invalid(
                    "mcpServers must be an object or a file path".into(),
                ));
            }
        };
        let source = match declared {
            Some(value) => Some(value),
            None if self.root.join(".mcp.json").is_file() => {
                Some(self.read_servers_file(".mcp.json")?)
            }
            None => None,
        };
        if let Some(Value::Object(map)) = source {
            let map = match map.get("mcpServers") {
                Some(Value::Object(inner)) => inner.clone(),
                _ => map,
            };
            for (name, entry) in &map {
                if let Some(server) = self.server(name, entry)? {
                    servers.push(server);
                }
            }
        }
        Ok(servers)
    }

    fn read_servers_file(&self, path: &str) -> Result<Value> {
        let file = super::manifest::confined(&self.root, path.trim_start_matches("./"))?;
        read_json(&file)
    }

    fn skills(&mut self, document: &Map<String, Value>) -> Result<Vec<Skill>> {
        let directories: Vec<String> = match document.get("skills") {
            None => vec!["skills".into()],
            Some(Value::String(path)) => vec![path.clone()],
            Some(Value::Array(items)) => items
                .iter()
                .map(|item| {
                    item.as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| Error::Invalid("skills must contain only paths".into()))
                })
                .collect::<Result<_>>()?,
            Some(_) => {
                return Err(Error::Invalid(
                    "skills must be a path or list of paths".into(),
                ));
            }
        };
        let mut skills = Vec::new();
        for directory in directories {
            let relative = directory.trim_start_matches("./").trim_end_matches('/');
            if relative.is_empty() {
                continue;
            }
            let Ok(base) = super::manifest::confined(&self.root, relative) else {
                if document.contains_key("skills") {
                    return Err(Error::Invalid(format!("Skill path not found: {directory}")));
                }
                continue;
            };
            if base.join("SKILL.md").is_file() {
                self.push_skill(&mut skills, relative);
                continue;
            }
            let mut children: Vec<_> = std::fs::read_dir(&base)?
                .filter_map(std::result::Result::ok)
                .filter(|entry| entry.path().join("SKILL.md").is_file())
                .filter_map(|entry| entry.file_name().into_string().ok())
                .collect();
            children.sort();
            for child in children {
                self.push_skill(&mut skills, &format!("{relative}/{child}"));
            }
        }
        Ok(skills)
    }

    fn commands(&mut self, document: &Map<String, Value>, skills: &mut Vec<Skill>) {
        let declared: Vec<&str> = match document.get("commands") {
            None => vec!["commands"],
            Some(Value::String(path)) => vec![path],
            Some(Value::Array(items)) => items.iter().filter_map(Value::as_str).collect(),
            Some(_) => {
                self.note("commands", "Only paths are supported; skipped");
                return;
            }
        };
        let mut files = Vec::new();
        for path in declared {
            let relative = path.trim_start_matches("./").trim_end_matches('/');
            let Ok(target) = super::manifest::confined(&self.root, relative) else {
                if document.contains_key("commands") {
                    self.note("commands", format!("Command path not found: {path}"));
                }
                continue;
            };
            if target.is_file() {
                files.push(relative.to_owned());
                continue;
            }
            let Ok(entries) = std::fs::read_dir(&target) else {
                continue;
            };
            let mut children: Vec<_> = entries
                .filter_map(std::result::Result::ok)
                .filter(|entry| entry.path().is_file())
                .filter_map(|entry| entry.file_name().into_string().ok())
                .map(|child| format!("{relative}/{child}"))
                .collect();
            children.sort();
            files.extend(children);
        }
        for file in files {
            let Some(stem) = file.strip_suffix(".md") else {
                continue;
            };
            let name = stem.rsplit('/').next().unwrap_or(stem);
            if validate_id(name).is_err() {
                self.note(
                    "commands",
                    format!("Command {name} has an invalid name; skipped"),
                );
            } else if skills.iter().any(|skill| skill.name == name) {
                self.note(
                    "commands",
                    format!("Command {name} repeats a skill; skipped"),
                );
            } else if skills.len() >= MAX_SKILLS {
                self.note("commands", "Too many skills and commands; the rest skipped");
                return;
            } else {
                skills.push(Skill {
                    name: name.to_owned(),
                    path: file,
                });
            }
        }
    }

    fn push_skill(&mut self, skills: &mut Vec<Skill>, relative: &str) {
        let name = relative.rsplit('/').next().unwrap_or(relative);
        if validate_id(name).is_err() {
            self.note(
                "skills",
                format!("Skill {name} has an invalid name; skipped"),
            );
        } else if skills.iter().any(|skill| skill.name == name) {
            self.note("skills", format!("Duplicate skill {name}; skipped"));
        } else {
            skills.push(Skill {
                name: name.to_owned(),
                path: relative.to_owned(),
            });
        }
    }
}

fn read_json(path: &Path) -> Result<Value> {
    if path.metadata()?.len() > MAX_DOCUMENT_BYTES {
        return Err(Error::Invalid(format!(
            "{} is larger than {MAX_DOCUMENT_BYTES} bytes",
            path.display()
        )));
    }
    Ok(serde_json::from_str(&std::fs::read_to_string(path)?)?)
}

pub fn load(root: &Path, descriptor: &Path) -> Result<Manifest> {
    let root = root.canonicalize()?;
    let value = read_json(descriptor)?;
    let document = value
        .as_object()
        .ok_or_else(|| Error::Invalid("plugin.json must contain an object".into()))?;
    let mut builder = Builder {
        root: root.clone(),
        inputs: BTreeMap::new(),
        diagnostics: Vec::new(),
    };
    for component in IGNORED {
        if document.contains_key(component) || root.join(component).is_dir() {
            builder.note(component, "Not loaded by WaveOS");
        }
    }
    builder.user_config(document);
    let mut skills = builder.skills(document)?;
    builder.commands(document, &mut skills);
    let mcp_servers = builder.servers(document)?;
    let text = |key: &str| {
        document
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
    };
    let mut manifest = Manifest {
        schema_version: 1,
        requires_waveos: None,
        resources: Vec::new(),
        name: text("name").to_owned(),
        version: match text("version") {
            "" => "0.0.0".to_owned(),
            version => version.to_owned(),
        },
        description: text("description").to_owned(),
        format: Format::AgentPlugin,
        inputs: builder.inputs.into_values().collect(),
        skills,
        mcp_servers,
        diagnostics: builder.diagnostics,
    };
    for server in std::mem::take(&mut manifest.mcp_servers) {
        match manifest.validate_transport(&server.transport) {
            Ok(()) => manifest.mcp_servers.push(server),
            Err(error) => manifest.diagnostics.push(Diagnostic {
                component: format!("mcpServers.{}", server.name),
                message: format!("Server skipped: {error}"),
            }),
        }
    }
    manifest.validate(&root)?;
    Ok(manifest)
}
