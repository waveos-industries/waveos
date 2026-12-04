use super::{
    manifest::{InputKind, Transport, confined, render},
    registry::{ExtensionRecord, InputValue},
};
use crate::{Error, Result, store::Store};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use wave_acp::McpServer;

const MAX_SKILL_PREVIEW_CHARS: usize = 400;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedSkill {
    pub extension: String,
    pub name: String,
    pub path: String,
    pub summary: String,
}

#[derive(Debug, Clone, Default)]
pub struct ResolvedProfile {
    pub mcp_servers: Vec<McpServer>,
    pub skills: Vec<ResolvedSkill>,
    pub secret_envs: Vec<String>,
}

impl ResolvedProfile {
    pub fn skills_prompt(&self) -> String {
        if self.skills.is_empty() {
            return String::new();
        }
        let mut out = String::from("\nActive extension skills:\n");
        for skill in &self.skills {
            out.push_str(&format!(
                "- {}/{} ({}): {}\n",
                skill.extension, skill.name, skill.path, skill.summary
            ));
        }
        out
    }
}

pub async fn resolve_for_profile(store: &Store, profile_id: &str) -> Result<ResolvedProfile> {
    let extensions = store.enabled_extensions(profile_id).await?;
    let mut resolved = ResolvedProfile::default();
    let mut seen_servers = BTreeSet::new();
    let mut seen_envs = BTreeSet::new();

    for record in &extensions {
        let inputs = store.effective_inputs(&record.name, profile_id).await?;
        let input_map: BTreeMap<&str, &InputValue> = inputs
            .iter()
            .map(|input| (input.input_id.as_str(), input))
            .collect();
        resolve_extension(
            record,
            &input_map,
            &mut seen_servers,
            &mut seen_envs,
            &mut resolved,
        )?;
    }
    resolved.secret_envs = seen_envs.into_iter().collect();
    Ok(resolved)
}

fn resolve_extension(
    record: &ExtensionRecord,
    input_map: &BTreeMap<&str, &InputValue>,
    seen_servers: &mut BTreeSet<String>,
    seen_envs: &mut BTreeSet<String>,
    out: &mut ResolvedProfile,
) -> Result<()> {
    let root = Path::new(&record.root_path).canonicalize().map_err(|_| {
        Error::Invalid(format!(
            "Installed extension files missing for {}",
            record.name
        ))
    })?;
    let root_text = root.to_string_lossy().into_owned();

    for skill in &record.manifest.skills {
        let dir = confined(&root, &skill.path)?;
        let skill_file = dir.join("SKILL.md");
        let content = std::fs::read_to_string(&skill_file)?;
        let summary = summarize_skill(&content);
        out.skills.push(ResolvedSkill {
            extension: record.name.clone(),
            name: skill.name.clone(),
            path: skill_file.to_string_lossy().into_owned(),
            summary,
        });
    }

    for server in &record.manifest.mcp_servers {
        let runtime_name = format!("{}-{}", record.name, server.name);
        if !seen_servers.insert(runtime_name.clone()) {
            continue;
        }
        let mut expand = |template: &str| -> Result<String> {
            let with_root = template.replace("{root}", &root_text);
            render(&with_root, &mut |id| {
                lookup_input(record, input_map, id, seen_envs)
            })
        };
        let converted = match &server.transport {
            Transport::Stdio { command, env } => {
                let mut parts = Vec::with_capacity(command.len());
                for part in command {
                    parts.push(expand(part)?);
                }
                let (program, args) = parts
                    .split_first()
                    .ok_or_else(|| Error::Invalid("MCP command cannot be empty".into()))?;
                let mut resolved_env = Vec::with_capacity(env.len());
                for (key, value) in env {
                    resolved_env.push((key.clone(), expand(value)?));
                }
                McpServer::Stdio {
                    name: runtime_name,
                    command: program.clone(),
                    args: args.to_vec(),
                    env: resolved_env,
                }
            }
            Transport::Http { url, headers } => {
                let mut resolved_headers = Vec::with_capacity(headers.len());
                for (key, value) in headers {
                    resolved_headers.push((key.clone(), expand(value)?));
                }
                McpServer::Http {
                    name: runtime_name,
                    url: expand(url)?,
                    headers: resolved_headers,
                }
            }
        };
        out.mcp_servers.push(converted);
    }
    Ok(())
}

fn lookup_input(
    record: &ExtensionRecord,
    input_map: &BTreeMap<&str, &InputValue>,
    id: &str,
    seen_envs: &mut BTreeSet<String>,
) -> Result<String> {
    let spec = record
        .manifest
        .input(id)
        .ok_or_else(|| Error::Invalid(format!("Undeclared input reference: {id}")))?;
    match spec.kind {
        InputKind::Secret => {
            let env_name = input_map
                .get(id)
                .map(|input| input.value.as_str())
                .or(spec.default_env.as_deref());
            let Some(env_name) = env_name else {
                if spec.required {
                    return Err(Error::Invalid(format!(
                        "Extension {} requires secret environment variable for {id}",
                        record.name
                    )));
                }
                return Ok(String::new());
            };
            seen_envs.insert(env_name.to_owned());
            match std::env::var(env_name) {
                Ok(value) => Ok(value),
                Err(_) if spec.required => Err(Error::Invalid(format!(
                    "Environment variable {env_name} is not set for extension {}",
                    record.name
                ))),
                Err(_) => Ok(String::new()),
            }
        }
        InputKind::String | InputKind::Boolean => match input_map.get(id) {
            Some(input) => Ok(input.value.clone()),
            None if spec.required => Err(Error::Invalid(format!(
                "Extension {} requires input {id}",
                record.name
            ))),
            None => Ok(String::new()),
        },
    }
}

fn summarize_skill(content: &str) -> String {
    let mut lines = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed == "---" {
            continue;
        }
        lines.push(trimmed);
        if lines.len() >= 3 {
            break;
        }
    }
    let joined = lines.join(" ");
    let mut out: String = joined.chars().take(MAX_SKILL_PREVIEW_CHARS).collect();
    if joined.chars().count() > MAX_SKILL_PREVIEW_CHARS {
        out.push_str("...");
    }
    out
}
