use super::manifest::{
    Format, InputKind, InputSpec, Manifest, McpAuth, McpServer, Skill, Transport, validate_env_name,
};
use crate::{Error, Result};
use serde::Deserialize;
use std::{collections::BTreeMap, path::Path};

pub const FILE_NAME: &str = "extension.toml";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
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
    let raw: Raw = toml::from_str(text)?;
    let mut mcp_servers = Vec::with_capacity(raw.mcp_servers.len());
    for server in raw.mcp_servers {
        mcp_servers.push(convert_server(server)?);
    }
    let manifest = Manifest {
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
