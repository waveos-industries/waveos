use super::resources::Resource;
use crate::{Error, Result, config::validate_endpoint, store::validate_id};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Component, Path, PathBuf},
};

pub const MAX_SKILLS: usize = 64;
pub const MAX_SERVERS: usize = 32;
pub const MAX_INPUTS: usize = 32;
const MAX_FIELD_CHARS: usize = 2_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Format {
    Wave,
    AgentPlugin,
}

impl Format {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Wave => "wave",
            Self::AgentPlugin => "agent-plugin",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "wave" => Ok(Self::Wave),
            "agent-plugin" => Ok(Self::AgentPlugin),
            other => Err(Error::Invalid(format!("Unknown extension format: {other}"))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InputKind {
    String,
    Boolean,
    Secret,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputSpec {
    pub id: String,
    pub label: String,
    pub kind: InputKind,
    pub required: bool,
    pub default_env: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Skill {
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Transport {
    Stdio {
        command: Vec<String>,
        env: BTreeMap<String, String>,
    },
    Http {
        url: String,
        headers: BTreeMap<String, String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpAuth {
    pub method: String,
    #[serde(default)]
    pub registration: String,
    #[serde(default)]
    pub issuer_url: Option<String>,
    #[serde(default)]
    pub scopes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpServer {
    pub name: String,
    pub transport: Transport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<McpAuth>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub component: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    #[serde(default = "first_schema")]
    pub schema_version: u32,
    #[serde(default)]
    pub requires_waveos: Option<String>,
    #[serde(default)]
    pub resources: Vec<Resource>,
    pub name: String,
    pub version: String,
    pub description: String,
    pub format: Format,
    pub inputs: Vec<InputSpec>,
    pub skills: Vec<Skill>,
    pub mcp_servers: Vec<McpServer>,
    pub diagnostics: Vec<Diagnostic>,
}

fn first_schema() -> u32 {
    1
}

impl Manifest {
    pub fn review_digest(&self) -> Result<String> {
        let payload = serde_json::to_vec(&(&self.inputs, &self.skills, &self.mcp_servers))?;
        Ok(format!("{:x}", Sha256::digest(payload)))
    }

    pub fn input(&self, id: &str) -> Option<&InputSpec> {
        self.inputs.iter().find(|input| input.id == id)
    }

    pub fn validate(&self, root: &Path) -> Result<()> {
        validate_id(&self.name).map_err(|_| {
            Error::Invalid(
                "Extension name must contain only letters, numbers, hyphens or underscores".into(),
            )
        })?;
        check_text("version", &self.version)?;
        if self.description.chars().count() > MAX_FIELD_CHARS {
            return Err(Error::Invalid("Extension description is too long".into()));
        }
        if self.inputs.len() > MAX_INPUTS
            || self.skills.len() > MAX_SKILLS
            || self.mcp_servers.len() > MAX_SERVERS
        {
            return Err(Error::Invalid(
                "Extension declares too many inputs, skills or MCP servers".into(),
            ));
        }
        let mut seen = BTreeSet::new();
        for input in &self.inputs {
            validate_id(&input.id)?;
            if !seen.insert(input.id.as_str()) {
                return Err(Error::Invalid(format!("Duplicate input: {}", input.id)));
            }
            if let Some(name) = &input.default_env {
                validate_env_name(name)?;
            }
            if input.default_env.is_some() && input.kind != InputKind::Secret {
                return Err(Error::Invalid(
                    "Only secret inputs can declare a default environment variable".into(),
                ));
            }
        }
        let root = root.canonicalize()?;
        let mut seen = BTreeSet::new();
        for skill in &self.skills {
            validate_id(&skill.name)?;
            if !seen.insert(skill.name.as_str()) {
                return Err(Error::Invalid(format!("Duplicate skill: {}", skill.name)));
            }
            if !skill_file(&root, &skill.path)?.is_file() {
                return Err(Error::Invalid(format!(
                    "Skill {} has no SKILL.md",
                    skill.name
                )));
            }
        }
        let mut seen = BTreeSet::new();
        for server in &self.mcp_servers {
            validate_id(&server.name)?;
            if !seen.insert(server.name.as_str()) {
                return Err(Error::Invalid(format!(
                    "Duplicate MCP server: {}",
                    server.name
                )));
            }
            self.validate_transport(&server.transport)?;
            if let Some(auth) = &server.auth {
                if !matches!(server.transport, Transport::Http { .. }) {
                    return Err(Error::Invalid(format!(
                        "MCP server {} auth is only supported on http transport",
                        server.name
                    )));
                }
                if auth.method != "oauth" {
                    return Err(Error::Invalid(format!(
                        "Unsupported MCP auth method: {}",
                        auth.method
                    )));
                }
                if !matches!(auth.registration.as_str(), "" | "dynamic") {
                    return Err(Error::Invalid(format!(
                        "Unsupported MCP auth registration: {}",
                        auth.registration
                    )));
                }
                if let Some(issuer) = &auth.issuer_url {
                    validate_endpoint(issuer)?;
                }
                for scope in &auth.scopes {
                    if scope.is_empty()
                        || scope.chars().any(|c| c.is_whitespace() || c.is_control())
                    {
                        return Err(Error::Invalid(format!("Invalid OAuth scope: {scope}")));
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn validate_transport(&self, transport: &Transport) -> Result<()> {
        match transport {
            Transport::Stdio { command, env } => {
                if command
                    .first()
                    .is_none_or(|program| program.trim().is_empty())
                {
                    return Err(Error::Invalid("MCP command cannot be empty".into()));
                }
                for part in command {
                    check_text("MCP command", part)?;
                    self.check_references(part)?;
                }
                self.validate_pairs(env, true)
            }
            Transport::Http { url, headers } => {
                validate_endpoint(url)?;
                self.validate_pairs(headers, false)
            }
        }
    }

    fn validate_pairs(&self, pairs: &BTreeMap<String, String>, environment: bool) -> Result<()> {
        for (key, value) in pairs {
            if environment {
                validate_env_name(key)?;
            } else if key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            {
                return Err(Error::Invalid(format!("Invalid header name: {key}")));
            }
            check_text("MCP value", value)?;
            self.check_references(value)?;
        }
        Ok(())
    }

    fn check_references(&self, value: &str) -> Result<()> {
        for id in references(value)? {
            if self.input(id).is_none() {
                return Err(Error::Invalid(format!(
                    "Reference to undeclared input: {id}"
                )));
            }
        }
        Ok(())
    }
}

fn check_text(label: &str, value: &str) -> Result<()> {
    if value.trim().is_empty()
        || value.chars().count() > MAX_FIELD_CHARS
        || value.chars().any(|c| c == '\0')
    {
        return Err(Error::Invalid(format!("Invalid {label}")));
    }
    Ok(())
}

pub fn validate_env_name(name: &str) -> Result<()> {
    let mut bytes = name.bytes();
    let valid = bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && name.len() <= 128
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_');
    if valid {
        Ok(())
    } else {
        Err(Error::Invalid(format!(
            "Invalid environment variable name: {name}"
        )))
    }
}

pub fn references(value: &str) -> Result<Vec<&str>> {
    let mut found = Vec::new();
    let mut rest = value;
    while let Some(start) = rest.find("{input:") {
        let after = &rest[start + "{input:".len()..];
        let end = after
            .find('}')
            .ok_or_else(|| Error::Invalid("Unterminated input reference".into()))?;
        found.push(&after[..end]);
        rest = &after[end + 1..];
    }
    Ok(found)
}

pub fn render(value: &str, lookup: &mut dyn FnMut(&str) -> Result<String>) -> Result<String> {
    let mut output = String::new();
    let mut rest = value;
    while let Some(start) = rest.find("{input:") {
        output.push_str(&rest[..start]);
        let after = &rest[start + "{input:".len()..];
        let end = after
            .find('}')
            .ok_or_else(|| Error::Invalid("Unterminated input reference".into()))?;
        output.push_str(&lookup(&after[..end])?);
        rest = &after[end + 1..];
    }
    output.push_str(rest);
    Ok(output)
}

pub(crate) fn skill_file(root: &Path, path: &str) -> Result<PathBuf> {
    let target = confined(root, path)?;
    let single = target.is_file() && target.extension().is_some_and(|kind| kind == "md");
    Ok(if single {
        target
    } else {
        target.join("SKILL.md")
    })
}

pub fn confined(root: &Path, relative: &str) -> Result<PathBuf> {
    let path = Path::new(relative);
    let safe = !relative.is_empty()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_) | Component::CurDir));
    if !safe {
        return Err(Error::Invalid(format!(
            "Path must stay inside the extension: {relative}"
        )));
    }
    let target = root
        .join(path)
        .canonicalize()
        .map_err(|_| Error::Invalid(format!("Path does not exist in the extension: {relative}")))?;
    if !target.starts_with(root) {
        return Err(Error::Invalid(format!(
            "Path escapes the extension: {relative}"
        )));
    }
    Ok(target)
}
