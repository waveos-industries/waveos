use super::{
    manifest::{InputKind, Transport, confined, render},
    oauth,
    registry::{ExtensionRecord, InputValue},
    secrets::{SecretStore, strip_secret_ref},
};
use crate::{Error, Result, redaction::Redactor, store::Store};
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
    pub secret_values: Vec<String>,
}

impl ResolvedProfile {
    pub fn redact_text(&self, text: &str) -> String {
        let mut redactor = Redactor::from_env(self.secret_envs.iter().map(String::as_str));
        redactor.extend(self.secret_values.iter().cloned());
        redactor.redact(text)
    }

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

#[derive(Default)]
struct ResolveAcc {
    seen_servers: BTreeSet<String>,
    seen_envs: BTreeSet<String>,
    seen_values: BTreeSet<String>,
    excluded: BTreeSet<String>,
    out: ResolvedProfile,
}

impl ResolveAcc {
    fn finish(mut self) -> ResolvedProfile {
        self.out.secret_envs = self.seen_envs.into_iter().collect();
        self.out.secret_values = self.seen_values.into_iter().collect();
        self.out
    }
}

pub async fn resolve_extension_for_profile(
    store: &Store,
    name: &str,
    profile_id: &str,
    secrets: &SecretStore,
) -> Result<ResolvedProfile> {
    let record = store.extension(name).await?;
    let inputs = store.effective_inputs(&record.name, profile_id).await?;
    let input_map: BTreeMap<&str, &InputValue> = inputs
        .iter()
        .map(|input| (input.input_id.as_str(), input))
        .collect();
    let mut acc = ResolveAcc::default();
    resolve_extension(&record, profile_id, &input_map, secrets, &mut acc).await?;
    Ok(acc.finish())
}

pub async fn resolve_for_profile(store: &Store, profile_id: &str) -> Result<ResolvedProfile> {
    resolve_for_profile_with_secrets(store, profile_id, &SecretStore::memory()).await
}

pub async fn resolve_for_profile_with_secrets(
    store: &Store,
    profile_id: &str,
    secrets: &SecretStore,
) -> Result<ResolvedProfile> {
    resolve_for_profile_excluding(store, profile_id, secrets, BTreeSet::new()).await
}

pub async fn resolve_for_profile_excluding(
    store: &Store,
    profile_id: &str,
    secrets: &SecretStore,
    excluded: BTreeSet<String>,
) -> Result<ResolvedProfile> {
    let extensions = store.enabled_extensions(profile_id).await?;
    let mut acc = ResolveAcc {
        excluded,
        ..ResolveAcc::default()
    };

    for record in &extensions {
        let inputs = store.effective_inputs(&record.name, profile_id).await?;
        let input_map: BTreeMap<&str, &InputValue> = inputs
            .iter()
            .map(|input| (input.input_id.as_str(), input))
            .collect();
        resolve_extension(record, profile_id, &input_map, secrets, &mut acc).await?;
    }
    Ok(acc.finish())
}

async fn resolve_extension(
    record: &ExtensionRecord,
    profile_id: &str,
    input_map: &BTreeMap<&str, &InputValue>,
    secrets: &SecretStore,
    acc: &mut ResolveAcc,
) -> Result<()> {
    let root = Path::new(&record.root_path).canonicalize().map_err(|_| {
        Error::Invalid(format!(
            "Installed extension files missing for {}",
            record.name
        ))
    })?;
    let root_text = root.to_string_lossy().into_owned();
    let mut stored = BTreeMap::new();
    for input in input_map.values() {
        if let Some(key) = strip_secret_ref(&input.value) {
            stored.insert(key.to_owned(), secrets.get(key).await?);
        }
    }

    for skill in &record.manifest.skills {
        let dir = confined(&root, &skill.path)?;
        let skill_file = dir.join("SKILL.md");
        let content = std::fs::read_to_string(&skill_file)?;
        let summary = summarize_skill(&content);
        acc.out.skills.push(ResolvedSkill {
            extension: record.name.clone(),
            name: skill.name.clone(),
            path: skill_file.to_string_lossy().into_owned(),
            summary,
        });
    }

    for server in &record.manifest.mcp_servers {
        let runtime_name = format!("{}-{}", record.name, server.name);
        if acc.excluded.contains(&runtime_name) || !acc.seen_servers.insert(runtime_name.clone()) {
            continue;
        }
        let mut expand = |template: &str| -> Result<String> {
            let with_root = template.replace("{root}", &root_text);
            render(&with_root, &mut |id| {
                lookup_input(
                    record,
                    input_map,
                    &stored,
                    id,
                    &mut acc.seen_envs,
                    &mut acc.seen_values,
                )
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
                let mut resolved_headers = Vec::with_capacity(headers.len() + 1);
                for (key, value) in headers {
                    resolved_headers.push((key.clone(), expand(value)?));
                }
                let resolved_url = expand(url)?;
                let has_auth_header = resolved_headers
                    .iter()
                    .any(|(k, _)| k.eq_ignore_ascii_case("authorization"));
                if !has_auth_header
                    && server
                        .auth
                        .as_ref()
                        .is_some_and(|auth| auth.method == "oauth")
                    && let Some(token) =
                        oauth::ensure_access_token(profile_id, &record.name, &server.name, secrets)
                            .await?
                {
                    acc.seen_values.insert(token.clone());
                    resolved_headers.push(("Authorization".into(), format!("Bearer {token}")));
                }
                McpServer::Http {
                    name: runtime_name,
                    url: resolved_url,
                    headers: resolved_headers,
                }
            }
        };
        acc.out.mcp_servers.push(converted);
    }
    Ok(())
}

fn lookup_input(
    record: &ExtensionRecord,
    input_map: &BTreeMap<&str, &InputValue>,
    stored: &BTreeMap<String, Option<String>>,
    id: &str,
    seen_envs: &mut BTreeSet<String>,
    seen_values: &mut BTreeSet<String>,
) -> Result<String> {
    let spec = record
        .manifest
        .input(id)
        .ok_or_else(|| Error::Invalid(format!("Undeclared input reference: {id}")))?;
    match spec.kind {
        InputKind::Secret => {
            let bound = input_map
                .get(id)
                .map(|input| input.value.as_str())
                .or(spec.default_env.as_deref());
            let Some(bound) = bound else {
                if spec.required {
                    return Err(Error::Invalid(format!(
                        "Extension {} requires secret for {id}",
                        record.name
                    )));
                }
                return Ok(String::new());
            };
            if let Some(key) = strip_secret_ref(bound) {
                return match stored.get(key).cloned().flatten() {
                    Some(value) => {
                        seen_values.insert(value.clone());
                        Ok(value)
                    }
                    None if spec.required => Err(Error::Invalid(format!(
                        "Stored secret for extension {} ({id}) is missing",
                        record.name
                    ))),
                    None => Ok(String::new()),
                };
            }
            seen_envs.insert(bound.to_owned());
            match std::env::var(bound) {
                Ok(value) => Ok(value),
                Err(_) if spec.required => Err(Error::Invalid(format!(
                    "Environment variable {bound} is not set for extension {}",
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
