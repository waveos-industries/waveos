use super::{
    cache::Cache,
    load,
    manifest::Manifest,
    registry::{
        ALL_PROFILES, ExtensionRecord, InputValue, InstallOutcome, Installation, missing_required,
        normalize_input, validate_profile_scope,
    },
    resources,
    trust::{Tier, check_install},
};
use crate::{Error, Result, config::Trust, store::Store};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::Path};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviewRequest {
    pub source: String,
    #[serde(default = "default_unverified")]
    pub tier: Tier,
    #[serde(default)]
    pub expected_digest: Option<String>,
}

fn default_unverified() -> Tier {
    Tier::Unverified
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviewResponse {
    pub manifest: Manifest,
    pub tier: Tier,
    pub tree_digest: String,
    pub artifact_digest: String,
    pub review_digest: String,
    pub requires_unverified_opt_in: bool,
    pub required_connections: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallRequest {
    pub source: String,
    #[serde(default = "default_unverified")]
    pub tier: Tier,
    #[serde(default)]
    pub origin_source: String,
    #[serde(default)]
    pub origin_entry: String,
    #[serde(default)]
    pub expected_digest: Option<String>,
    #[serde(default)]
    pub confirm_review_digest: Option<String>,
    #[serde(default)]
    pub allow_unverified: bool,
    #[serde(default)]
    pub profile_id: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub inputs: BTreeMap<String, String>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallResult {
    pub extension: ExtensionRecord,
    pub attached_only: bool,
    pub enabled: bool,
    pub missing_required_inputs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateRequest {
    pub source: String,
    #[serde(default = "default_unverified")]
    pub tier: Tier,
    #[serde(default)]
    pub expected_digest: Option<String>,
    #[serde(default)]
    pub confirm_review_digest: Option<String>,
    #[serde(default)]
    pub allow_unverified: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateResult {
    pub extension: ExtensionRecord,
    pub disabled_profiles: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchUpdateItem {
    pub name: String,
    pub status: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtensionView {
    pub extension: ExtensionRecord,
    pub enabled_for_active: bool,
    pub installations: Vec<Installation>,
    pub inputs: Vec<InputValue>,
    pub missing_required_inputs: Vec<String>,
}

fn consent_digest(manifest: &Manifest, tree_digest: &str) -> Result<String> {
    let reviewed = format!("{}:{tree_digest}", manifest.review_digest()?);
    Ok(format!("{:x}", Sha256::digest(reviewed.as_bytes())))
}

async fn prune_unreferenced(cache: &Cache, store: &Store) -> Result<usize> {
    if store.any_active_run().await? {
        return Ok(0);
    }
    let referenced = store.referenced_roots().await?;
    cache.prune(referenced).await.map_err(|error| {
        Error::Invalid(format!(
            "Removing unused extension packages failed: {error}"
        ))
    })
}

async fn discard(cache: &Cache, store: &Store, error: Error) -> Error {
    match prune_unreferenced(cache, store).await {
        Ok(_) => error,
        Err(cleanup) => Error::Invalid(format!("{error}; {cleanup}")),
    }
}

pub async fn preview_install(root: &Path, request: &PreviewRequest) -> Result<PreviewResponse> {
    let cache = Cache::new(root);
    let staged = cache
        .stage(&request.source, request.expected_digest.as_deref())
        .await?;
    let manifest = load(&staged.path)?;
    let review_digest = consent_digest(&manifest, &staged.tree_digest)?;
    Ok(PreviewResponse {
        required_connections: resources::required_connections(&manifest),
        manifest,
        tier: request.tier,
        tree_digest: staged.tree_digest,
        artifact_digest: staged.artifact_digest,
        review_digest,
        requires_unverified_opt_in: !request.tier.verified(),
    })
}

pub async fn install(
    root: &Path,
    store: &Store,
    trust: &Trust,
    request: &InstallRequest,
) -> Result<InstallResult> {
    validate_profile_scope(&request.profile_id)?;
    if request.profile_id != ALL_PROFILES {
        store.profile(&request.profile_id).await?;
    }
    let cache = Cache::new(root);
    let staged = cache
        .stage(&request.source, request.expected_digest.as_deref())
        .await?;
    let manifest = match load(&staged.path) {
        Ok(manifest) => manifest,
        Err(error) => {
            return Err(discard(&cache, store, error).await);
        }
    };
    let review_digest = consent_digest(&manifest, &staged.tree_digest)?;
    if let Err(error) = check_install(
        request.tier,
        trust,
        request.allow_unverified,
        request.confirm_review_digest.as_deref(),
        &review_digest,
    ) {
        return Err(discard(&cache, store, error).await);
    }

    let mut normalized = Vec::with_capacity(request.inputs.len());
    for (id, value) in &request.inputs {
        match normalize_input(&manifest, id, value) {
            Ok(input) => normalized.push(input),
            Err(error) => {
                return Err(discard(&cache, store, error).await);
            }
        }
    }
    let missing = missing_required(&manifest, &normalized);
    let effective_enabled = request.enabled && missing.is_empty();
    let record = ExtensionRecord {
        name: manifest.name.clone(),
        version: manifest.version.clone(),
        description: manifest.description.clone(),
        format: manifest.format,
        tier: request.tier,
        origin_source: request.origin_source.clone(),
        origin_entry: request.origin_entry.clone(),
        artifact_digest: staged.artifact_digest,
        tree_digest: staged.tree_digest,
        root_path: staged.path.to_string_lossy().into_owned(),
        manifest,
        installed_at: String::new(),
        updated_at: String::new(),
    };
    let outcome = match store
        .install_extension(&record, &request.profile_id, effective_enabled, &normalized)
        .await
    {
        Ok(outcome) => outcome,
        Err(error) => {
            return Err(discard(&cache, store, error).await);
        }
    };
    prune_unreferenced(&cache, store).await?;
    let stored = store.extension(&record.name).await?;
    Ok(InstallResult {
        extension: stored,
        attached_only: outcome == InstallOutcome::Attached,
        enabled: effective_enabled,
        missing_required_inputs: missing,
    })
}

pub async fn update(
    root: &Path,
    store: &Store,
    trust: &Trust,
    name: &str,
    request: &UpdateRequest,
) -> Result<UpdateResult> {
    let previous = store.extension(name).await?;
    let cache = Cache::new(root);
    let staged = cache
        .stage(&request.source, request.expected_digest.as_deref())
        .await?;
    let manifest = match load(&staged.path) {
        Ok(manifest) => manifest,
        Err(error) => {
            return Err(discard(&cache, store, error).await);
        }
    };
    if manifest.name != previous.name {
        let error = Error::Invalid(format!(
            "Update archive declares extension {}, expected {}",
            manifest.name, previous.name
        ));
        return Err(discard(&cache, store, error).await);
    }
    let review_digest = consent_digest(&manifest, &staged.tree_digest)?;
    if let Err(error) = check_install(
        request.tier,
        trust,
        request.allow_unverified,
        request.confirm_review_digest.as_deref(),
        &review_digest,
    ) {
        return Err(discard(&cache, store, error).await);
    }

    let expanded = resources::expansion(&previous.manifest, &manifest);
    if !expanded.is_empty() && request.confirm_review_digest.is_none() {
        let error = Error::Invalid(format!(
            "This update adds or changes capabilities and needs approval of its preview digest: {}",
            expanded.join(", ")
        ));
        return Err(discard(&cache, store, error).await);
    }

    let replacement = ExtensionRecord {
        name: previous.name.clone(),
        version: manifest.version.clone(),
        description: manifest.description.clone(),
        format: manifest.format,
        tier: request.tier,
        origin_source: previous.origin_source.clone(),
        origin_entry: previous.origin_entry.clone(),
        artifact_digest: staged.artifact_digest,
        tree_digest: staged.tree_digest,
        root_path: staged.path.to_string_lossy().into_owned(),
        manifest,
        installed_at: previous.installed_at.clone(),
        updated_at: String::new(),
    };
    let disabled_profiles = match store.replace_extension(&replacement).await {
        Ok(disabled) => disabled,
        Err(error) => {
            return Err(discard(&cache, store, error).await);
        }
    };
    prune_unreferenced(&cache, store).await?;
    Ok(UpdateResult {
        extension: store.extension(name).await?,
        disabled_profiles,
    })
}

pub async fn batch_update(
    root: &Path,
    store: &Store,
    trust: &Trust,
    items: &[(String, UpdateRequest)],
) -> Vec<BatchUpdateItem> {
    let mut results = Vec::with_capacity(items.len());
    for (name, request) in items {
        match update(root, store, trust, name, request).await {
            Ok(_) => results.push(BatchUpdateItem {
                name: name.clone(),
                status: "updated".into(),
                error: None,
            }),
            Err(error) => results.push(BatchUpdateItem {
                name: name.clone(),
                status: "failed".into(),
                error: Some(error.to_string()),
            }),
        }
    }
    results
}

pub async fn remove(root: &Path, store: &Store, name: &str, profile_id: &str) -> Result<bool> {
    let removed_package = store.detach_extension(name, profile_id).await?;
    if removed_package {
        prune_unreferenced(&Cache::new(root), store).await?;
    }
    Ok(removed_package)
}

pub async fn list_views(store: &Store, profile_id: &str) -> Result<Vec<ExtensionView>> {
    let records = store.extensions().await?;
    let mut views = Vec::with_capacity(records.len());
    for extension in records {
        let enabled_for_active = store.is_enabled(&extension.name, profile_id).await?;
        let installations = store.installations(&extension.name).await?;
        let inputs = store.effective_inputs(&extension.name, profile_id).await?;
        let missing_required_inputs = missing_required(&extension.manifest, &inputs);
        views.push(ExtensionView {
            extension,
            enabled_for_active,
            installations,
            inputs,
            missing_required_inputs,
        });
    }
    Ok(views)
}
