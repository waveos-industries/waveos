use super::{
    manifest::{Format, InputKind, Manifest},
    secrets::validate_secret_ref,
    trust::Tier,
};
use crate::{
    Error, Result,
    profile::DEFAULT_PROFILE_ID,
    store::{Store, validate_id},
};
use serde::{Deserialize, Serialize};
use sqlx::{Row, sqlite::SqliteRow};
use std::collections::BTreeMap;

pub const ALL_PROFILES: &str = "";
const MAX_VALUE_CHARS: usize = 2_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionRecord {
    pub name: String,
    pub version: String,
    pub description: String,
    pub format: Format,
    pub tier: Tier,
    pub origin_source: String,
    pub origin_entry: String,
    pub artifact_digest: String,
    pub tree_digest: String,
    pub root_path: String,
    pub manifest: Manifest,
    pub installed_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Installation {
    pub profile_id: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputValue {
    pub input_id: String,
    pub secret: bool,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallOutcome {
    Created,
    Attached,
}

fn record_from_row(row: &SqliteRow) -> Result<ExtensionRecord> {
    let manifest: Manifest = serde_json::from_str(row.try_get::<&str, _>("manifest_json")?)?;
    Ok(ExtensionRecord {
        name: row.try_get("name")?,
        version: row.try_get("version")?,
        description: row.try_get("description")?,
        format: Format::parse(row.try_get::<&str, _>("format")?)?,
        tier: Tier::parse(row.try_get::<&str, _>("tier")?)?,
        origin_source: row.try_get("origin_source")?,
        origin_entry: row.try_get("origin_entry")?,
        artifact_digest: row.try_get("artifact_digest")?,
        tree_digest: row.try_get("tree_digest")?,
        root_path: row.try_get("root_path")?,
        manifest,
        installed_at: row.try_get("installed_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

macro_rules! select_extensions {
    ($tail:literal) => {
        concat!(
            "SELECT name, version, description, format, tier, origin_source, origin_entry, artifact_digest, tree_digest, root_path, manifest_json, installed_at, updated_at FROM extensions",
            $tail
        )
    };
}

pub fn validate_profile_scope(profile_id: &str) -> Result<()> {
    if profile_id != ALL_PROFILES {
        validate_id(profile_id)?;
    }
    Ok(())
}

pub fn normalize_input(manifest: &Manifest, input_id: &str, value: &str) -> Result<InputValue> {
    let spec = manifest
        .input(input_id)
        .ok_or_else(|| Error::Invalid(format!("Unknown input: {input_id}")))?;
    let value = value.trim();
    if value.is_empty() || value.chars().count() > MAX_VALUE_CHARS || value.contains('\0') {
        return Err(Error::Invalid(format!(
            "Invalid value for input {input_id}"
        )));
    }
    match spec.kind {
        InputKind::Secret => validate_secret_ref(value)?,
        InputKind::Boolean => {
            if !matches!(value, "true" | "false") {
                return Err(Error::Invalid(format!(
                    "Input {input_id} must be true or false"
                )));
            }
        }
        InputKind::String => {}
    }
    Ok(InputValue {
        input_id: input_id.to_owned(),
        secret: spec.kind == InputKind::Secret,
        value: value.to_owned(),
    })
}

pub fn missing_required(manifest: &Manifest, inputs: &[InputValue]) -> Vec<String> {
    manifest
        .inputs
        .iter()
        .filter(|spec| spec.required)
        .filter(|spec| {
            let bound = inputs.iter().any(|input| input.input_id == spec.id);
            !(bound || spec.kind == InputKind::Secret && spec.default_env.is_some())
        })
        .map(|spec| spec.id.clone())
        .collect()
}

impl Store {
    pub async fn extensions(&self) -> Result<Vec<ExtensionRecord>> {
        sqlx::query(select_extensions!(" ORDER BY name"))
            .fetch_all(self.reader())
            .await?
            .iter()
            .map(record_from_row)
            .collect()
    }

    pub async fn extension(&self, name: &str) -> Result<ExtensionRecord> {
        self.find_extension(name)
            .await?
            .ok_or_else(|| Error::NotFound(format!("Unknown extension: {name}")))
    }

    pub async fn find_extension(&self, name: &str) -> Result<Option<ExtensionRecord>> {
        sqlx::query(select_extensions!(" WHERE name = ?"))
            .bind(name)
            .fetch_optional(self.reader())
            .await?
            .as_ref()
            .map(record_from_row)
            .transpose()
    }

    pub async fn installations(&self, name: &str) -> Result<Vec<Installation>> {
        sqlx::query(
            "SELECT profile_id, enabled FROM extension_installations WHERE extension_name = ? ORDER BY profile_id",
        )
        .bind(name)
        .fetch_all(self.reader())
        .await?
        .iter()
        .map(|row| {
            Ok(Installation {
                profile_id: row.try_get("profile_id")?,
                enabled: row.try_get::<i64, _>("enabled")? == 1,
            })
        })
        .collect()
    }

    pub async fn extension_inputs(&self, name: &str, profile_id: &str) -> Result<Vec<InputValue>> {
        sqlx::query(
            "SELECT input_id, secret, value FROM extension_inputs WHERE extension_name = ? AND profile_id = ? ORDER BY input_id",
        )
        .bind(name)
        .bind(profile_id)
        .fetch_all(self.reader())
        .await?
        .iter()
        .map(input_from_row)
        .collect()
    }

    pub async fn effective_inputs(&self, name: &str, profile_id: &str) -> Result<Vec<InputValue>> {
        let mut merged = BTreeMap::new();
        for scope in [ALL_PROFILES, profile_id] {
            for input in self.extension_inputs(name, scope).await? {
                merged.insert(input.input_id.clone(), input);
            }
        }
        Ok(merged.into_values().collect())
    }

    pub async fn is_enabled(&self, name: &str, profile_id: &str) -> Result<bool> {
        let enabled: Option<i64> = sqlx::query_scalar(
            "SELECT COALESCE((SELECT enabled FROM extension_installations WHERE extension_name = ?1 AND profile_id = ?2), (SELECT enabled FROM extension_installations WHERE extension_name = ?1 AND profile_id = ''))",
        )
        .bind(name)
        .bind(profile_id)
        .fetch_one(self.reader())
        .await?;
        Ok(enabled == Some(1))
    }

    pub async fn enabled_extensions(&self, profile_id: &str) -> Result<Vec<ExtensionRecord>> {
        sqlx::query(select_extensions!(
            " WHERE COALESCE((SELECT enabled FROM extension_installations WHERE extension_name = extensions.name AND profile_id = ?1), (SELECT enabled FROM extension_installations WHERE extension_name = extensions.name AND profile_id = ''), 0) = 1 ORDER BY name"
        ))
        .bind(profile_id)
        .fetch_all(self.reader())
        .await?
        .iter()
        .map(record_from_row)
        .collect()
    }

    pub async fn install_extension(
        &self,
        record: &ExtensionRecord,
        profile_id: &str,
        enabled: bool,
        inputs: &[InputValue],
    ) -> Result<InstallOutcome> {
        validate_profile_scope(profile_id)?;
        let mut tx = self.writer().begin_with("BEGIN IMMEDIATE").await?;
        let existing: Option<String> =
            sqlx::query_scalar("SELECT tree_digest FROM extensions WHERE name = ?")
                .bind(&record.name)
                .fetch_optional(&mut *tx)
                .await?;
        let outcome = match existing {
            None => {
                sqlx::query("INSERT INTO extensions (name, version, description, format, tier, origin_source, origin_entry, artifact_digest, tree_digest, root_path, manifest_json) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")
                    .bind(&record.name)
                    .bind(&record.version)
                    .bind(&record.description)
                    .bind(record.format.as_str())
                    .bind(record.tier.as_str())
                    .bind(&record.origin_source)
                    .bind(&record.origin_entry)
                    .bind(&record.artifact_digest)
                    .bind(&record.tree_digest)
                    .bind(&record.root_path)
                    .bind(serde_json::to_string(&record.manifest)?)
                    .execute(&mut *tx)
                    .await?;
                InstallOutcome::Created
            }
            Some(digest) if digest == record.tree_digest => InstallOutcome::Attached,
            Some(_) => {
                return Err(Error::Invalid(format!(
                    "{} is already installed with different content; update it instead",
                    record.name
                )));
            }
        };
        sqlx::query(
            "INSERT INTO extension_installations (extension_name, profile_id, enabled) VALUES (?, ?, ?) ON CONFLICT (extension_name, profile_id) DO UPDATE SET enabled = excluded.enabled",
        )
        .bind(&record.name)
        .bind(profile_id)
        .bind(i64::from(enabled))
        .execute(&mut *tx)
        .await?;
        for input in inputs {
            sqlx::query(
                "INSERT INTO extension_inputs (extension_name, profile_id, input_id, secret, value) VALUES (?, ?, ?, ?, ?) ON CONFLICT (extension_name, profile_id, input_id) DO UPDATE SET secret = excluded.secret, value = excluded.value, updated_at = CURRENT_TIMESTAMP",
            )
            .bind(&record.name)
            .bind(profile_id)
            .bind(&input.input_id)
            .bind(i64::from(input.secret))
            .bind(&input.value)
            .execute(&mut *tx)
            .await?;
        }
        super::resources::activate(&mut tx, &record.name, &record.manifest).await?;
        tx.commit().await?;
        self.touch();
        Ok(outcome)
    }

    pub async fn replace_extension(&self, record: &ExtensionRecord) -> Result<Vec<String>> {
        let mut tx = self.writer().begin_with("BEGIN IMMEDIATE").await?;
        let updated = sqlx::query("UPDATE extensions SET version = ?, description = ?, format = ?, tier = ?, origin_source = ?, origin_entry = ?, artifact_digest = ?, tree_digest = ?, root_path = ?, manifest_json = ?, updated_at = CURRENT_TIMESTAMP WHERE name = ?")
            .bind(&record.version)
            .bind(&record.description)
            .bind(record.format.as_str())
            .bind(record.tier.as_str())
            .bind(&record.origin_source)
            .bind(&record.origin_entry)
            .bind(&record.artifact_digest)
            .bind(&record.tree_digest)
            .bind(&record.root_path)
            .bind(serde_json::to_string(&record.manifest)?)
            .bind(&record.name)
            .execute(&mut *tx)
            .await?;
        if updated.rows_affected() != 1 {
            return Err(Error::Invalid(format!(
                "Unknown extension: {}",
                record.name
            )));
        }
        let declared: Vec<&str> = record
            .manifest
            .inputs
            .iter()
            .map(|input| input.id.as_str())
            .collect();
        let stored = sqlx::query(
            "SELECT profile_id, input_id, secret, value FROM extension_inputs WHERE extension_name = ?",
        )
        .bind(&record.name)
        .fetch_all(&mut *tx)
        .await?;
        let mut by_profile: BTreeMap<String, Vec<InputValue>> = BTreeMap::new();
        for row in &stored {
            let profile: String = row.try_get("profile_id")?;
            let input = input_from_row(row)?;
            let spec = record.manifest.input(&input.input_id);
            let keep = declared.contains(&input.input_id.as_str())
                && spec.is_some_and(|spec| (spec.kind == InputKind::Secret) == input.secret);
            if keep {
                by_profile.entry(profile).or_default().push(input);
            } else {
                sqlx::query(
                    "DELETE FROM extension_inputs WHERE extension_name = ? AND profile_id = ? AND input_id = ?",
                )
                .bind(&record.name)
                .bind(&profile)
                .bind(&input.input_id)
                .execute(&mut *tx)
                .await?;
            }
        }
        let attachments = sqlx::query(
            "SELECT profile_id FROM extension_installations WHERE extension_name = ? AND enabled = 1",
        )
        .bind(&record.name)
        .fetch_all(&mut *tx)
        .await?;
        let shared = by_profile.get(ALL_PROFILES).cloned().unwrap_or_default();
        let mut disabled = Vec::new();
        for row in &attachments {
            let profile: String = row.try_get("profile_id")?;
            let mut effective = shared.clone();
            if profile != ALL_PROFILES {
                effective.extend(by_profile.get(&profile).cloned().unwrap_or_default());
            }
            if !missing_required(&record.manifest, &effective).is_empty() {
                sqlx::query(
                    "UPDATE extension_installations SET enabled = 0 WHERE extension_name = ? AND profile_id = ?",
                )
                .bind(&record.name)
                .bind(&profile)
                .execute(&mut *tx)
                .await?;
                disabled.push(profile);
            }
        }
        super::resources::activate(&mut tx, &record.name, &record.manifest).await?;
        tx.commit().await?;
        self.touch();
        Ok(disabled)
    }

    pub async fn set_extension_enabled(
        &self,
        name: &str,
        profile_id: &str,
        enabled: bool,
    ) -> Result<()> {
        validate_profile_scope(profile_id)?;
        let record = self.extension(name).await?;
        if enabled {
            let inputs = self.effective_inputs(name, profile_id).await?;
            let missing = missing_required(&record.manifest, &inputs);
            if !missing.is_empty() {
                return Err(Error::Invalid(format!(
                    "Configure required inputs first: {}",
                    missing.join(", ")
                )));
            }
        }
        sqlx::query(
            "INSERT INTO extension_installations (extension_name, profile_id, enabled) VALUES (?, ?, ?) ON CONFLICT (extension_name, profile_id) DO UPDATE SET enabled = excluded.enabled",
        )
        .bind(name)
        .bind(profile_id)
        .bind(i64::from(enabled))
        .execute(self.writer())
        .await
        .map_err(|error| profile_missing(error, profile_id))?;
        self.touch();
        Ok(())
    }

    pub async fn set_extension_input(
        &self,
        name: &str,
        profile_id: &str,
        input_id: &str,
        value: Option<&str>,
    ) -> Result<()> {
        validate_profile_scope(profile_id)?;
        let record = self.extension(name).await?;
        match value {
            Some(value) => {
                let input = normalize_input(&record.manifest, input_id, value)?;
                sqlx::query(
                    "INSERT INTO extension_inputs (extension_name, profile_id, input_id, secret, value) VALUES (?, ?, ?, ?, ?) ON CONFLICT (extension_name, profile_id, input_id) DO UPDATE SET secret = excluded.secret, value = excluded.value, updated_at = CURRENT_TIMESTAMP",
                )
                .bind(name)
                .bind(profile_id)
                .bind(&input.input_id)
                .bind(i64::from(input.secret))
                .bind(&input.value)
                .execute(self.writer())
                .await
                .map_err(|error| profile_missing(error, profile_id))?;
            }
            None => {
                if record.manifest.input(input_id).is_none() {
                    return Err(Error::Invalid(format!("Unknown input: {input_id}")));
                }
                sqlx::query(
                    "DELETE FROM extension_inputs WHERE extension_name = ? AND profile_id = ? AND input_id = ?",
                )
                .bind(name)
                .bind(profile_id)
                .bind(input_id)
                .execute(self.writer())
                .await?;
            }
        }
        self.touch();
        Ok(())
    }

    pub async fn detach_extension(&self, name: &str, profile_id: &str) -> Result<bool> {
        validate_profile_scope(profile_id)?;
        let mut tx = self.writer().begin_with("BEGIN IMMEDIATE").await?;
        let others: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM extension_installations WHERE extension_name = ? AND profile_id <> ?",
        )
        .bind(name)
        .bind(profile_id)
        .fetch_one(&mut *tx)
        .await?;
        super::resources::deactivate(&mut tx, name, profile_id, others == 0).await?;
        sqlx::query("DELETE FROM extension_inputs WHERE extension_name = ? AND profile_id = ?")
            .bind(name)
            .bind(profile_id)
            .execute(&mut *tx)
            .await?;
        let removed = sqlx::query(
            "DELETE FROM extension_installations WHERE extension_name = ? AND profile_id = ?",
        )
        .bind(name)
        .bind(profile_id)
        .execute(&mut *tx)
        .await?;
        if removed.rows_affected() != 1 {
            return Err(Error::Invalid(format!(
                "{name} is not installed for this scope"
            )));
        }
        let remaining: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM extensions WHERE name = ?")
            .bind(name)
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;
        self.touch();
        Ok(remaining == 0)
    }

    pub async fn referenced_roots(&self) -> Result<Vec<String>> {
        Ok(
            sqlx::query_scalar("SELECT DISTINCT root_path FROM extensions")
                .fetch_all(self.reader())
                .await?,
        )
    }

    pub async fn active_profile_id(&self) -> Result<String> {
        Ok(self
            .active_profile()
            .await
            .map_or_else(|_| DEFAULT_PROFILE_ID.to_owned(), |profile| profile.id))
    }
}

fn input_from_row(row: &SqliteRow) -> Result<InputValue> {
    Ok(InputValue {
        input_id: row.try_get("input_id")?,
        secret: row.try_get::<i64, _>("secret")? == 1,
        value: row.try_get("value")?,
    })
}

fn profile_missing(error: sqlx::Error, profile_id: &str) -> Error {
    match &error {
        sqlx::Error::Database(database) if database.message().contains("profile_not_found") => {
            Error::NotFound(format!("Unknown profile: {profile_id}"))
        }
        _ => Error::Database(error),
    }
}
