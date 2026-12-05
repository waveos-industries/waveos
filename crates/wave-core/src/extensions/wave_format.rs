use super::manifest::{
    Format, InputKind, InputSpec, Manifest, McpAuth, McpServer, Skill, Transport, validate_env_name,
};
use super::resources::{self, Declaration, ResourceKind};
use crate::{Error, Result, store::validate_id};
use serde::Deserialize;
use std::{collections::BTreeMap, path::Path};

pub const FILE_NAME: &str = "extension.toml";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    #[serde(default = "first_schema")]
    schema_version: u32,
    #[serde(default)]
    requires_waveos: Option<String>,
    #[serde(default)]
    agents: Vec<RawResource>,
    #[serde(default)]
    loops: Vec<RawResource>,
    name: String,
    version: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    inputs: Vec<RawInput>,
    #[serde(default)]
    skills: Vec<RawSkill>,
    #[serde(default)]
    mcp_servers: Vec<RawServer>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawResource {
    name: String,
    path: String,
}

fn first_schema() -> u32 {
    1
}

fn version_parts(version: &str) -> Result<[u64; 3]> {
    let mut parts = [0_u64; 3];
    let mut found = version.split('.');
    for part in &mut parts {
        *part = found
            .next()
            .and_then(|value| value.parse().ok())
            .ok_or_else(|| Error::Invalid(format!("Version must be x.y.z: {version}")))?;
    }
    if found.next().is_some() {
        return Err(Error::Invalid(format!("Version must be x.y.z: {version}")));
    }
    Ok(parts)
}

fn check_compatibility(text: &str) -> Result<()> {
    let header: toml::Table = toml::from_str(text)?;
    let schema = header
        .get("schema_version")
        .map_or(Some(1), toml::Value::as_integer);
    if !matches!(schema, Some(1 | 2)) {
        return Err(Error::Invalid(
            "Unsupported package schema; update WaveOS to install it".into(),
        ));
    }
    if let Some(required) = header.get("requires_waveos").and_then(toml::Value::as_str)
        && version_parts(required)? > version_parts(env!("CARGO_PKG_VERSION"))?
    {
        return Err(Error::Invalid(format!(
            "Package requires WaveOS {required} or newer"
        )));
    }
    if schema == Some(1) && (header.contains_key("agents") || header.contains_key("loops")) {
        return Err(Error::Invalid(
            "Agents and Loops require schema_version = 2".into(),
        ));
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawInput {
    id: String,
    #[serde(default)]
    label: String,
    #[serde(rename = "type")]
    kind: InputKind,
    #[serde(default)]
    required: bool,
    #[serde(default)]
    default_env: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSkill {
    name: String,
    path: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAuth {
    method: String,
    #[serde(default)]
    registration: String,
    #[serde(default)]
    issuer_url: Option<String>,
    #[serde(default)]
    scopes: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawServer {
    name: String,
    transport: String,
    #[serde(default)]
    command: Vec<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    #[serde(default)]
    auth: Option<RawAuth>,
}

pub fn parse(root: &Path, text: &str) -> Result<Manifest> {
    check_compatibility(text)?;
    let raw: Raw = toml::from_str(text)?;
    let declarations: Vec<Declaration> = raw
        .agents
        .into_iter()
        .map(|item| (ResourceKind::Agent, item))
        .chain(raw.loops.into_iter().map(|item| (ResourceKind::Loop, item)))
        .map(|(kind, item)| Declaration {
            kind,
            name: item.name,
            path: item.path,
        })
        .collect();
    let mut mcp_servers = Vec::with_capacity(raw.mcp_servers.len());
    for server in raw.mcp_servers {
        mcp_servers.push(convert_server(server)?);
    }
    validate_id(&raw.name)?;
    let manifest = Manifest {
        schema_version: raw.schema_version,
        requires_waveos: raw.requires_waveos,
        resources: resources::load(root, &raw.name, &declarations)?,
        name: raw.name,
        version: raw.version,
        description: raw.description,
        format: Format::Wave,
        inputs: raw
            .inputs
            .into_iter()
            .map(|input| InputSpec {
                label: if input.label.is_empty() {
                    input.id.clone()
                } else {
                    input.label
                },
                id: input.id,
                kind: input.kind,
                required: input.required,
                default_env: input.default_env,
            })
            .collect(),
        skills: raw
            .skills
            .into_iter()
            .map(|skill| Skill {
                name: skill.name,
                path: skill.path,
            })
            .collect(),
        mcp_servers,
        diagnostics: Vec::new(),
    };
    manifest.validate(root)?;
    Ok(manifest)
}

fn convert_server(raw: RawServer) -> Result<McpServer> {
    for key in raw.env.keys() {
        validate_env_name(key)?;
    }
    let transport = match raw.transport.as_str() {
        "stdio" => {
            if raw.url.is_some() || !raw.headers.is_empty() {
                return Err(Error::Invalid(format!(
                    "MCP server {} mixes stdio and http fields",
                    raw.name
                )));
            }
            Transport::Stdio {
                command: raw.command,
                env: raw.env,
            }
        }
        "http" => {
            if !raw.command.is_empty() || !raw.env.is_empty() {
                return Err(Error::Invalid(format!(
                    "MCP server {} mixes stdio and http fields",
                    raw.name
                )));
            }
            Transport::Http {
                url: raw.url.ok_or_else(|| {
                    Error::Invalid(format!("MCP server {} needs a url", raw.name))
                })?,
                headers: raw.headers,
            }
        }
        other => {
            return Err(Error::Invalid(format!(
                "Unsupported MCP transport: {other}"
            )));
        }
    };
    let auth = raw.auth.map(|auth| McpAuth {
        method: auth.method,
        registration: auth.registration,
        issuer_url: auth.issuer_url,
        scopes: auth.scopes,
    });
    Ok(McpServer {
        name: raw.name,
        transport,
        auth,
    })
}
