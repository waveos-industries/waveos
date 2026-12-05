use super::{
    manifest::{Manifest, confined},
    registry::ALL_PROFILES,
};
use crate::{
    Error, Result,
    agents::{AgentDefinition, publish_on},
    loops::LoopDefinition,
    store::validate_id,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

pub const MAX_RESOURCES: usize = 32;
const MAX_RESOURCE_BYTES: u64 = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ResourceKind {
    Agent,
    Loop,
}

impl ResourceKind {
    fn name(self) -> &'static str {
        match self {
            Self::Agent => "agent",
            Self::Loop => "loop",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resource {
    pub kind: ResourceKind,
    pub name: String,
    pub id: String,
    pub digest: String,
    pub definition: Value,
}

pub struct Declaration {
    pub kind: ResourceKind,
    pub name: String,
    pub path: String,
}

pub fn load(root: &Path, package: &str, declarations: &[Declaration]) -> Result<Vec<Resource>> {
    if declarations.len() > MAX_RESOURCES {
        return Err(Error::Invalid(
            "Extension declares too many resources".into(),
        ));
    }
    let root = root.canonicalize()?;
    let mut seen = BTreeSet::new();
    let mut agents = BTreeMap::new();
    for declaration in declarations {
        validate_id(&declaration.name)?;
        if !seen.insert((declaration.kind, declaration.name.as_str())) {
            return Err(Error::Invalid(format!(
                "Duplicate {}: {}",
                declaration.kind.name(),
                declaration.name
            )));
        }
        if declaration.kind == ResourceKind::Agent {
            agents.insert(
                declaration.name.clone(),
                format!("{package}-{}", declaration.name),
            );
        }
    }
    let mut resources = Vec::with_capacity(declarations.len());
    for declaration in declarations {
        let path = confined(&root, &declaration.path)?;
        if std::fs::metadata(&path)?.len() > MAX_RESOURCE_BYTES {
            return Err(Error::Invalid(format!(
                "Resource file is too large: {}",
                declaration.path
            )));
        }
        let id = format!("{package}-{}", declaration.name);
        validate_id(&id)?;
        let mut value: Value = serde_json::from_str(&std::fs::read_to_string(&path)?)
            .map_err(|error| Error::Invalid(format!("{}: {error}", declaration.path)))?;
        let fields = value
            .as_object_mut()
            .ok_or_else(|| Error::Invalid(format!("{} must be an object", declaration.path)))?;
        fields.insert("id".into(), json!(id));
        if declaration.kind == ResourceKind::Loop {
            for key in ["agent", "reviewer"] {
                let local = fields
                    .get(key)
                    .and_then(Value::as_str)
                    .and_then(|name| agents.get(name));
                if let Some(namespaced) = local {
                    let namespaced = json!(namespaced);
                    fields.insert(key.into(), namespaced);
                }
            }
        }
        let invalid =
            |error: serde_json::Error| Error::Invalid(format!("{}: {error}", declaration.path));
        let definition = match declaration.kind {
            ResourceKind::Agent => {
                let agent: AgentDefinition = serde_json::from_value(value).map_err(invalid)?;
                agent.validate()?;
                serde_json::to_value(agent)?
            }
            ResourceKind::Loop => {
                let definition: LoopDefinition = serde_json::from_value(value).map_err(invalid)?;
                if !definition.context.is_empty() {
                    return Err(Error::Invalid(
                        "A packaged Loop cannot reference project context files".into(),
                    ));
                }
                definition.validate(&root)?;
                serde_json::to_value(definition)?
            }
        };
        resources.push(Resource {
            kind: declaration.kind,
            name: declaration.name.clone(),
            id,
            digest: format!(
                "{:x}",
                Sha256::digest(serde_json::to_string(&definition)?.as_bytes())
            ),
            definition,
        });
    }
    Ok(resources)
}

pub fn required_connections(manifest: &Manifest) -> Vec<String> {
    manifest
        .resources
        .iter()
        .filter(|resource| resource.kind == ResourceKind::Agent)
        .filter_map(|resource| resource.definition["connections"].as_array())
        .flatten()
        .filter_map(|value| value.as_str().map(str::to_owned))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

pub fn expansion(previous: &Manifest, next: &Manifest) -> Vec<String> {
    let servers = next
        .mcp_servers
        .iter()
        .filter(|server| !previous.mcp_servers.contains(server))
        .map(|server| format!("MCP server {}", server.name));
    let inputs = next
        .inputs
        .iter()
        .filter(|input| !previous.inputs.iter().any(|old| old.id == input.id))
        .map(|input| format!("input {}", input.id));
    let resources = next
        .resources
        .iter()
        .filter(|resource| {
            !previous.resources.iter().any(|old| {
                old.kind == resource.kind && old.id == resource.id && old.digest == resource.digest
            })
        })
        .map(|resource| format!("{} {}", resource.kind.name(), resource.id));
    servers.chain(inputs).chain(resources).collect()
}

pub(crate) async fn activate(
    connection: &mut SqliteConnection,
    package: &str,
    manifest: &Manifest,
) -> Result<()> {
    let profiles: Vec<String> = sqlx::query_scalar(
        "SELECT profile_id FROM extension_installations WHERE extension_name = ?",
    )
    .bind(package)
    .fetch_all(&mut *connection)
    .await?;
    let owned: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT profile_id, kind, resource_id FROM package_resources WHERE extension_name = ?",
    )
    .bind(package)
    .fetch_all(&mut *connection)
    .await?;
    for (profile, kind, id) in &owned {
        let declared = manifest
            .resources
            .iter()
            .any(|resource| resource.kind.name() == kind && &resource.id == id);
        if !declared {
            withdraw(connection, package, profile, kind, id).await?;
        }
    }
    for resource in &manifest.resources {
        match resource.kind {
            ResourceKind::Agent => {
                for profile in &profiles {
                    activate_agent(connection, package, profile, resource).await?;
                }
            }
            ResourceKind::Loop => activate_loop(connection, package, resource).await?,
        }
    }
    Ok(())
}

async fn activate_agent(
    connection: &mut SqliteConnection,
    package: &str,
    profile: &str,
    resource: &Resource,
) -> Result<()> {
    let owner = owner(connection, profile, ResourceKind::Agent, &resource.id).await?;
    let active: Option<i64> =
        sqlx::query_scalar("SELECT revision FROM agent_active WHERE profile_id = ? AND id = ?")
            .bind(profile)
            .bind(&resource.id)
            .fetch_optional(&mut *connection)
            .await?;
    let owned = owner
        .as_ref()
        .is_some_and(|(extension, _)| extension == package);
    let taken: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM agent_active WHERE id = ? AND profile_id IN (?, ''))",
    )
    .bind(&resource.id)
    .bind(profile)
    .fetch_one(&mut *connection)
    .await?;
    if taken && !owned {
        return Err(taken_error(&resource.id));
    }
    let unchanged = active.is_some()
        && owner
            .as_ref()
            .is_some_and(|(_, digest)| digest == &resource.digest);
    if !unchanged {
        let definition: AgentDefinition = serde_json::from_value(resource.definition.clone())?;
        publish_on(connection, profile, &definition, active).await?;
    }
    remember(connection, package, profile, resource).await
}

async fn activate_loop(
    connection: &mut SqliteConnection,
    package: &str,
    resource: &Resource,
) -> Result<()> {
    let owner = owner(connection, ALL_PROFILES, ResourceKind::Loop, &resource.id).await?;
    let retired_by: Option<String> =
        sqlx::query_scalar("SELECT extension_name FROM loop_retired WHERE id = ?")
            .bind(&resource.id)
            .fetch_optional(&mut *connection)
            .await?;
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM loop_definitions WHERE id = ?)")
            .bind(&resource.id)
            .fetch_one(&mut *connection)
            .await?;
    let ours = owner
        .as_ref()
        .is_some_and(|(extension, _)| extension == package)
        || retired_by.as_deref() == Some(package);
    if exists && !ours {
        return Err(taken_error(&resource.id));
    }
    if !owner
        .as_ref()
        .is_some_and(|(_, digest)| digest == &resource.digest)
    {
        let definition: LoopDefinition = serde_json::from_value(resource.definition.clone())?;
        crate::loops::publish_on(connection, &definition).await?;
    }
    remember(connection, package, ALL_PROFILES, resource).await
}

async fn owner(
    connection: &mut SqliteConnection,
    profile: &str,
    kind: ResourceKind,
    id: &str,
) -> Result<Option<(String, String)>> {
    Ok(sqlx::query_as(
        "SELECT extension_name, digest FROM package_resources \
         WHERE profile_id = ? AND kind = ? AND resource_id = ?",
    )
    .bind(profile)
    .bind(kind.name())
    .bind(id)
    .fetch_optional(connection)
    .await?)
}

async fn remember(
    connection: &mut SqliteConnection,
    package: &str,
    profile: &str,
    resource: &Resource,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO package_resources (profile_id, kind, resource_id, extension_name, digest) \
         VALUES (?, ?, ?, ?, ?) ON CONFLICT (profile_id, kind, resource_id) \
         DO UPDATE SET digest = excluded.digest",
    )
    .bind(profile)
    .bind(resource.kind.name())
    .bind(&resource.id)
    .bind(package)
    .bind(&resource.digest)
    .execute(connection)
    .await?;
    Ok(())
}

async fn withdraw(
    connection: &mut SqliteConnection,
    package: &str,
    profile: &str,
    kind: &str,
    id: &str,
) -> Result<()> {
    if kind == "agent" {
        sqlx::query("DELETE FROM agent_active WHERE profile_id = ? AND id = ?")
            .bind(profile)
            .bind(id)
            .execute(&mut *connection)
            .await?;
    } else {
        sqlx::query("INSERT OR REPLACE INTO loop_retired (id, extension_name) VALUES (?, ?)")
            .bind(id)
            .bind(package)
            .execute(&mut *connection)
            .await?;
    }
    sqlx::query(
        "DELETE FROM package_resources WHERE profile_id = ? AND kind = ? AND resource_id = ?",
    )
    .bind(profile)
    .bind(kind)
    .bind(id)
    .execute(connection)
    .await?;
    Ok(())
}

pub(crate) async fn deactivate(
    connection: &mut SqliteConnection,
    package: &str,
    profile: &str,
    last_installation: bool,
) -> Result<()> {
    let owned: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT profile_id, kind, resource_id FROM package_resources \
         WHERE extension_name = ? AND (profile_id = ? OR ?)",
    )
    .bind(package)
    .bind(profile)
    .bind(last_installation)
    .fetch_all(&mut *connection)
    .await?;
    let owned: Vec<_> = owned
        .into_iter()
        .filter(|(_, kind, _)| kind == "agent" || last_installation)
        .collect();
    let mut dependents = BTreeSet::new();
    for (_, kind, id) in &owned {
        let query = if kind == "agent" {
            "SELECT id FROM tasks WHERE json_extract(payload, '$.agent') = ?1 \
             AND json_extract(payload, '$.state') NOT IN ('Done', 'Canceled') \
             UNION SELECT id FROM loop_runs WHERE status <> 'finished' \
             AND (json_extract(definition_snapshot, '$.agent') = ?1 \
             OR json_extract(definition_snapshot, '$.reviewer') = ?1)"
        } else {
            "SELECT id FROM loop_runs WHERE status <> 'finished' AND definition_id = ?1"
        };
        let found: Vec<String> = sqlx::query_scalar(query)
            .bind(id)
            .fetch_all(&mut *connection)
            .await?;
        dependents.extend(found);
    }
    if !dependents.is_empty() {
        return Err(Error::Conflict(format!(
            "Pending work depends on {package}: {}",
            dependents.into_iter().collect::<Vec<_>>().join(", ")
        )));
    }
    for (profile, kind, id) in &owned {
        withdraw(connection, package, profile, kind, id).await?;
    }
    Ok(())
}

fn taken_error(id: &str) -> Error {
    Error::Conflict(format!(
        "Resource {id} already exists and does not belong to this package"
    ))
}
