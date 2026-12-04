use super::{CatalogEntry, MAX_ERROR_BYTES, MAX_RESPONSE_BYTES};
use crate::{
    Error, Result,
    config::validate_endpoint,
    extensions::trust::Tier,
    net::{ReadFailure, Redirects, http_client, read_capped},
    store::validate_id,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Debug, Clone)]
pub struct FetchedCatalog {
    pub document_digest: String,
    pub entries: Vec<CatalogEntry>,
}

pub struct FetchFailure {
    pub message: String,
    pub class: &'static str,
}

impl FetchFailure {
    fn new(class: &'static str, message: impl Into<String>) -> Self {
        let raw = message.into();
        let truncated = if raw.len() > MAX_ERROR_BYTES {
            let mut end = MAX_ERROR_BYTES;
            while !raw.is_char_boundary(end) {
                end = end.saturating_sub(1);
            }
            raw[..end].to_owned()
        } else {
            raw
        };
        Self {
            message: truncated,
            class,
        }
    }
}

pub async fn fetch(
    source_name: &str,
    location: &str,
) -> std::result::Result<FetchedCatalog, FetchFailure> {
    let (bytes, base_dir) = load_bytes(location).await?;
    let document_digest = format!("{:x}", Sha256::digest(&bytes));
    let value: Value = serde_json::from_slice(&bytes)
        .map_err(|error| FetchFailure::new("parse", format!("Invalid catalog JSON: {error}")))?;
    let entries = parse_document(source_name, &value, base_dir.as_deref())
        .map_err(|error| FetchFailure::new("parse", error.to_string()))?;
    Ok(FetchedCatalog {
        document_digest,
        entries,
    })
}

async fn load_bytes(
    location: &str,
) -> std::result::Result<(Vec<u8>, Option<PathBuf>), FetchFailure> {
    if let Some(local) = local_catalog_path(location) {
        let (file, base) = resolve_local_file(&local)
            .map_err(|error| FetchFailure::new("invalid", error.to_string()))?;
        let size = file
            .metadata()
            .map_err(|error| FetchFailure::new("network", error.to_string()))?
            .len();
        if size > MAX_RESPONSE_BYTES as u64 {
            return Err(FetchFailure::new(
                "invalid",
                "Catalog document exceeds 2 MiB limit",
            ));
        }
        let bytes = std::fs::read(&file)
            .map_err(|error| FetchFailure::new("network", error.to_string()))?;
        return Ok((bytes, Some(base)));
    }

    let url = resolve_remote_url(location)
        .map_err(|error| FetchFailure::new("invalid", error.to_string()))?;
    let client = http_client(Duration::from_secs(15), Redirects::Validated)
        .map_err(|error| FetchFailure::new("network", error.to_string()))?;
    let response = client.get(&url).send().await.map_err(|error| {
        if error.is_timeout() {
            FetchFailure::new("timeout", format!("Catalog request timed out: {error}"))
        } else {
            FetchFailure::new("network", format!("Catalog request failed: {error}"))
        }
    })?;
    if !response.status().is_success() {
        return Err(FetchFailure::new(
            "network",
            format!("Catalog returned HTTP {}", response.status()),
        ));
    }
    let bytes =
        read_capped(response, MAX_RESPONSE_BYTES)
            .await
            .map_err(|failure| match failure {
                ReadFailure::TooLarge(_) => {
                    FetchFailure::new("invalid", "Catalog response exceeds 2 MiB limit")
                }
                ReadFailure::Transport(error) if error.is_timeout() => {
                    FetchFailure::new("timeout", error.to_string())
                }
                ReadFailure::Transport(error) => FetchFailure::new("network", error.to_string()),
            })?;
    Ok((bytes, None))
}

fn local_catalog_path(location: &str) -> Option<PathBuf> {
    if let Some(stripped) = location.strip_prefix("file://") {
        Some(PathBuf::from(stripped))
    } else if !location.contains("://") && !location.starts_with("github:") {
        Some(PathBuf::from(location))
    } else {
        None
    }
}

fn resolve_local_file(path: &Path) -> Result<(PathBuf, PathBuf)> {
    if path.is_file() {
        let base = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        return Ok((path.to_path_buf(), base));
    }
    if path.is_dir() {
        for candidate in [
            "v3/extensions.json",
            "extensions.json",
            ".claude-plugin/marketplace.json",
            "marketplace.json",
        ] {
            let file = path.join(candidate);
            if file.is_file() {
                return Ok((file, path.to_path_buf()));
            }
        }
    }
    Err(Error::Invalid(format!(
        "No catalog file found at {}",
        path.display()
    )))
}

fn resolve_remote_url(location: &str) -> Result<String> {
    let url = if let Some(repo) = location.strip_prefix("github:") {
        let clean = repo.trim().trim_matches('/');
        if clean.split('/').count() != 2 {
            return Err(Error::Invalid(format!("Invalid GitHub source: {location}")));
        }
        format!("https://raw.githubusercontent.com/{clean}/main/.claude-plugin/marketplace.json")
    } else if location.ends_with(".json") {
        location.to_owned()
    } else {
        format!("{}/v3/extensions.json", location.trim_end_matches('/'))
    };
    validate_endpoint(&url)?;
    Ok(url)
}

fn parse_document(
    source_name: &str,
    value: &Value,
    base_dir: Option<&Path>,
) -> Result<Vec<CatalogEntry>> {
    if let Some(entries) = value.get("entries").and_then(Value::as_array) {
        let version = value
            .get("manifest_version")
            .and_then(Value::as_u64)
            .unwrap_or(3);
        if version != 3 {
            return Err(Error::Invalid(format!(
                "Unsupported catalog manifest_version: {version}"
            )));
        }
        return parse_v3_entries(source_name, entries, base_dir);
    }
    if let Some(plugins) = value.get("plugins").and_then(Value::as_array) {
        return parse_plugin_entries(source_name, plugins, base_dir);
    }
    Err(Error::Invalid(
        "Catalog must contain either v3 'entries' or plugin 'plugins' array".into(),
    ))
}

fn parse_v3_entries(
    source_name: &str,
    entries: &[Value],
    base_dir: Option<&Path>,
) -> Result<Vec<CatalogEntry>> {
    let mut out = Vec::with_capacity(entries.len());
    for entry in entries {
        let Some(entry_id) = entry.get("entry_id").and_then(Value::as_str) else {
            continue;
        };
        if validate_id(entry_id).is_err() {
            continue;
        }
        let name = entry
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(entry_id)
            .to_owned();
        let description = entry
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let version = entry
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let tier = entry
            .get("tier")
            .and_then(Value::as_str)
            .and_then(|value| Tier::parse(value).ok())
            .unwrap_or(Tier::Unverified);
        let category = entry
            .pointer("/x-compozy/category")
            .or_else(|| entry.get("category"))
            .and_then(Value::as_str)
            .unwrap_or("general")
            .to_owned();
        let featured = entry
            .pointer("/x-compozy/featured")
            .or_else(|| entry.get("featured"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let digest_sha256 = entry
            .get("digest_sha256")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let mut payload = entry.clone();
        if let (Some(base), Some(artifact)) =
            (base_dir, entry.get("artifact_url").and_then(Value::as_str))
            && !artifact.contains("://")
            && let Some(obj) = payload.as_object_mut()
        {
            let resolved = base.join(artifact);
            obj.insert(
                "artifact_url".into(),
                Value::String(resolved.to_string_lossy().into_owned()),
            );
        }
        out.push(CatalogEntry {
            source: source_name.to_owned(),
            entry_id: entry_id.to_owned(),
            name,
            description,
            version,
            tier,
            category,
            featured,
            digest_sha256,
            payload,
        });
    }
    Ok(out)
}

fn parse_plugin_entries(
    source_name: &str,
    plugins: &[Value],
    base_dir: Option<&Path>,
) -> Result<Vec<CatalogEntry>> {
    let mut out = Vec::with_capacity(plugins.len());
    for plugin in plugins.iter().take(1_000) {
        let Some(name) = plugin.get("name").and_then(Value::as_str) else {
            continue;
        };
        if validate_id(name).is_err() {
            continue;
        }
        let description = plugin
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let version = plugin
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or("0.0.0")
            .to_owned();
        let category = plugin
            .get("category")
            .and_then(Value::as_str)
            .unwrap_or("plugins")
            .to_owned();
        let raw_source = plugin
            .get("source")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let artifact_url = if let Some(base) = base_dir
            && !raw_source.is_empty()
            && !raw_source.contains("://")
        {
            base.join(raw_source.trim_start_matches("./"))
                .to_string_lossy()
                .into_owned()
        } else {
            raw_source.to_owned()
        };
        let payload = json!({
            "entry_id": name,
            "name": name,
            "description": description,
            "version": version,
            "format": "agent-plugin",
            "tier": "community",
            "category": category,
            "artifact_url": artifact_url,
        });
        out.push(CatalogEntry {
            source: source_name.to_owned(),
            entry_id: name.to_owned(),
            name: name.to_owned(),
            description,
            version,
            tier: Tier::Community,
            category,
            featured: false,
            digest_sha256: String::new(),
            payload,
        });
    }
    Ok(out)
}
