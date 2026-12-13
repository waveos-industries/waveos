use super::{
    BrowsePage, BrowseQuery, CatalogEntry, CatalogSection, DEFAULT_CATALOG_URL, DEFAULT_TTL_SECS,
    MarketplaceSource, RefreshResult, SectionsResponse, SourceKind, source,
};
use crate::{
    Error, Result,
    extensions::trust::Tier,
    store::{Store, validate_id},
};
use sqlx::{Row, sqlite::SqliteRow};
use std::{
    collections::BTreeMap,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

const RESERVED_NAMES: [&str; 2] = ["compozy", "compozy-catalog"];
const DEFAULT_CATALOG: &str = "waveos-catalog";
const DUPLICATE_PRIORITY: [&str; 2] = [DEFAULT_CATALOG, "waveos-plugins"];
const RETIRED_PRESETS: [&str; 3] = ["claude-plugins-official", "compozy-plugins", "openai-codex"];
const PRESETS: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../catalog/v3/marketplaces.json"
));

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(0))
        .unwrap_or(0)
}

fn source_from_row(row: &SqliteRow) -> Result<MarketplaceSource> {
    Ok(MarketplaceSource {
        name: row.try_get("name")?,
        kind: SourceKind::parse(row.try_get::<&str, _>("kind")?)?,
        location: row.try_get("location")?,
        enabled: row.try_get::<i64, _>("enabled")? == 1,
        created_at: row.try_get("created_at")?,
        fetched_at: row.try_get("fetched_at")?,
        stale: row.try_get::<i64, _>("stale")? == 1,
        last_error: row.try_get("last_error")?,
        error_class: row.try_get("error_class")?,
        document_digest: row.try_get("document_digest")?,
        entries: row.try_get("entries")?,
        generation: row.try_get("generation")?,
    })
}

fn entry_from_row(row: &SqliteRow) -> Result<CatalogEntry> {
    Ok(CatalogEntry {
        source: row.try_get("source")?,
        entry_id: row.try_get("entry_id")?,
        name: row.try_get("name")?,
        description: row.try_get("description")?,
        version: row.try_get("version")?,
        tier: Tier::parse(row.try_get::<&str, _>("tier")?)?,
        category: row.try_get("category")?,
        featured: row.try_get::<i64, _>("featured")? == 1,
        digest_sha256: row.try_get("digest_sha256")?,
        payload: serde_json::from_str(row.try_get::<&str, _>("payload_json")?)?,
    })
}

impl Store {
    pub async fn ensure_builtin_marketplaces(&self) -> Result<()> {
        let presets = source::parse_presets(PRESETS)?;
        let mut tx = self.writer().begin_with("BEGIN IMMEDIATE").await?;
        let moved = sqlx::query(
            "INSERT INTO marketplace_sources (name, kind, location, enabled) VALUES (?, 'feed', ?, 1) ON CONFLICT (name) DO UPDATE SET kind = 'feed', location = excluded.location WHERE location <> excluded.location",
        )
        .bind(DEFAULT_CATALOG)
        .bind(DEFAULT_CATALOG_URL)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if moved > 0 {
            sqlx::query("DELETE FROM marketplace_catalog_state WHERE source = ?")
                .bind(DEFAULT_CATALOG)
                .execute(&mut *tx)
                .await?;
        }
        for name in RETIRED_PRESETS {
            sqlx::query("DELETE FROM marketplace_sources WHERE kind = 'preset' AND name = ?")
                .bind(name)
                .execute(&mut *tx)
                .await?;
        }
        for preset in presets {
            sqlx::query(
                "INSERT INTO marketplace_sources (name, kind, location, enabled) VALUES (?, 'preset', ?, ?) ON CONFLICT (name) DO NOTHING",
            )
            .bind(&preset.name)
            .bind(&preset.source)
            .bind(i64::from(preset.enabled_by_default))
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn refresh_stale_marketplace(&self) -> Result<()> {
        let now = now_secs();
        for src in self.marketplace_sources().await? {
            if src.enabled && now - src.fetched_at > DEFAULT_TTL_SECS {
                self.refresh_marketplace_source(&src.name).await?;
            }
        }
        Ok(())
    }

    pub async fn marketplace_sources(&self) -> Result<Vec<MarketplaceSource>> {
        sqlx::query(
            "SELECT s.name, s.kind, s.location, s.enabled, s.created_at, COALESCE(st.fetched_at, 0) AS fetched_at, COALESCE(st.stale, 0) AS stale, COALESCE(st.last_error, '') AS last_error, COALESCE(st.error_class, '') AS error_class, COALESCE(st.document_digest, '') AS document_digest, COALESCE(st.entries, 0) AS entries, COALESCE(st.generation, 0) AS generation FROM marketplace_sources s LEFT JOIN marketplace_catalog_state st ON st.source = s.name ORDER BY CASE s.kind WHEN 'feed' THEN 0 WHEN 'preset' THEN 1 ELSE 2 END, s.name",
        )
        .fetch_all(self.reader())
        .await?
        .iter()
        .map(source_from_row)
        .collect()
    }

    pub async fn marketplace_source(&self, name: &str) -> Result<MarketplaceSource> {
        sqlx::query(
            "SELECT s.name, s.kind, s.location, s.enabled, s.created_at, COALESCE(st.fetched_at, 0) AS fetched_at, COALESCE(st.stale, 0) AS stale, COALESCE(st.last_error, '') AS last_error, COALESCE(st.error_class, '') AS error_class, COALESCE(st.document_digest, '') AS document_digest, COALESCE(st.entries, 0) AS entries, COALESCE(st.generation, 0) AS generation FROM marketplace_sources s LEFT JOIN marketplace_catalog_state st ON st.source = s.name WHERE s.name = ?",
        )
        .bind(name)
        .fetch_optional(self.reader())
        .await?
        .as_ref()
        .map(source_from_row)
        .transpose()?
        .ok_or_else(|| Error::NotFound(format!("Unknown marketplace source: {name}")))
    }

    pub async fn add_marketplace_source(
        &self,
        name: &str,
        kind: SourceKind,
        location: &str,
        enabled: bool,
    ) -> Result<MarketplaceSource> {
        validate_id(name)?;
        if kind == SourceKind::Custom && RESERVED_NAMES.contains(&name) {
            return Err(Error::Invalid(format!(
                "Marketplace source name {name} is reserved"
            )));
        }
        let location = location.trim();
        if location.is_empty() || location.len() > 2048 {
            return Err(Error::Invalid("Invalid marketplace source location".into()));
        }
        sqlx::query(
            "INSERT INTO marketplace_sources (name, kind, location, enabled) VALUES (?, ?, ?, ?)",
        )
        .bind(name)
        .bind(kind.as_str())
        .bind(location)
        .bind(i64::from(enabled))
        .execute(self.writer())
        .await
        .map_err(|error| match &error {
            sqlx::Error::Database(db) if db.is_unique_violation() => {
                Error::Conflict(format!("Marketplace source {name} already exists"))
            }
            _ => Error::Database(error),
        })?;
        self.touch();
        self.marketplace_source(name).await
    }

    pub async fn set_marketplace_source_enabled(
        &self,
        name: &str,
        enabled: bool,
    ) -> Result<MarketplaceSource> {
        let existing = self.marketplace_source(name).await?;
        if existing.kind == SourceKind::Feed && !enabled {
            return Err(Error::Invalid("Feed source cannot be disabled".into()));
        }
        sqlx::query("UPDATE marketplace_sources SET enabled = ? WHERE name = ?")
            .bind(i64::from(enabled))
            .bind(name)
            .execute(self.writer())
            .await?;
        self.touch();
        self.marketplace_source(name).await
    }

    pub async fn remove_marketplace_source(&self, name: &str) -> Result<()> {
        let existing = self.marketplace_source(name).await?;
        if existing.kind != SourceKind::Custom {
            return Err(Error::Invalid(format!(
                "{} source {name} cannot be deleted",
                existing.kind.as_str()
            )));
        }
        sqlx::query("DELETE FROM marketplace_sources WHERE name = ?")
            .bind(name)
            .execute(self.writer())
            .await?;
        self.touch();
        Ok(())
    }

    pub async fn refresh_marketplace_source(&self, name: &str) -> Result<RefreshResult> {
        let src = self.marketplace_source(name).await?;
        match source::fetch(&src.name, &src.location).await {
            Ok(fetched) => {
                let mut tx = self.writer().begin_with("BEGIN IMMEDIATE").await?;
                sqlx::query("DELETE FROM marketplace_catalog_entries WHERE source = ?")
                    .bind(&src.name)
                    .execute(&mut *tx)
                    .await?;
                for entry in &fetched.entries {
                    sqlx::query(
                        "INSERT INTO marketplace_catalog_entries (source, entry_id, name, description, version, tier, category, featured, digest_sha256, payload_json) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                    )
                    .bind(&entry.source)
                    .bind(&entry.entry_id)
                    .bind(&entry.name)
                    .bind(&entry.description)
                    .bind(&entry.version)
                    .bind(entry.tier.as_str())
                    .bind(&entry.category)
                    .bind(i64::from(entry.featured))
                    .bind(&entry.digest_sha256)
                    .bind(serde_json::to_string(&entry.payload)?)
                    .execute(&mut *tx)
                    .await?;
                }
                let count = i64::try_from(fetched.entries.len()).unwrap_or(0);
                let now = now_secs();
                sqlx::query(
                    "INSERT INTO marketplace_catalog_state (source, fetched_at, stale, last_error, error_class, document_digest, entries, generation) VALUES (?, ?, 0, '', '', ?, ?, 1) ON CONFLICT (source) DO UPDATE SET fetched_at = excluded.fetched_at, stale = 0, last_error = '', error_class = '', document_digest = excluded.document_digest, entries = excluded.entries, generation = marketplace_catalog_state.generation + 1",
                )
                .bind(&src.name)
                .bind(now)
                .bind(&fetched.document_digest)
                .bind(count)
                .execute(&mut *tx)
                .await?;
                tx.commit().await?;
                self.touch();
                Ok(RefreshResult {
                    source: src.name,
                    ok: true,
                    entries: fetched.entries.len(),
                    stale: false,
                    error: None,
                    error_class: None,
                })
            }
            Err(failure) => {
                sqlx::query(
                    "INSERT INTO marketplace_catalog_state (source, fetched_at, stale, last_error, error_class, document_digest, entries, generation) VALUES (?, 0, 1, ?, ?, '', 0, 0) ON CONFLICT (source) DO UPDATE SET stale = 1, last_error = excluded.last_error, error_class = excluded.error_class",
                )
                .bind(&src.name)
                .bind(&failure.message)
                .bind(failure.class)
                .execute(self.writer())
                .await?;
                self.touch();
                Ok(RefreshResult {
                    source: src.name,
                    ok: false,
                    entries: usize::try_from(src.entries).unwrap_or(0),
                    stale: true,
                    error: Some(failure.message),
                    error_class: Some(failure.class.to_owned()),
                })
            }
        }
    }

    pub async fn refresh_marketplace(&self) -> Result<Vec<RefreshResult>> {
        let sources = self.marketplace_sources().await?;
        let mut results = Vec::new();
        for src in sources {
            if src.enabled {
                results.push(self.refresh_marketplace_source(&src.name).await?);
            }
        }
        Ok(results)
    }

    pub async fn marketplace_entry(
        &self,
        source_name: &str,
        entry_id: &str,
    ) -> Result<CatalogEntry> {
        sqlx::query(
            "SELECT source, entry_id, name, description, version, tier, category, featured, digest_sha256, payload_json FROM marketplace_catalog_entries WHERE source = ? AND entry_id = ?",
        )
        .bind(source_name)
        .bind(entry_id)
        .fetch_optional(self.reader())
        .await?
        .as_ref()
        .map(entry_from_row)
        .transpose()?
        .ok_or_else(|| Error::NotFound(format!("Unknown marketplace entry: {source_name}/{entry_id}")))
    }

    async fn matching_entries(&self, query: &BrowseQuery) -> Result<(Vec<CatalogEntry>, bool)> {
        let sources = self.marketplace_sources().await?;
        let now = now_secs();
        let stale = sources.iter().any(|s| {
            s.enabled && (s.stale || s.fetched_at == 0 || now - s.fetched_at > DEFAULT_TTL_SECS)
        });
        let rows = sqlx::query(
            "SELECT e.source, e.entry_id, e.name, e.description, e.version, e.tier, e.category, e.featured, e.digest_sha256, e.payload_json FROM marketplace_catalog_entries e INNER JOIN marketplace_sources s ON s.name = e.source WHERE s.enabled = 1 ORDER BY e.name COLLATE NOCASE, e.source, e.entry_id",
        )
        .fetch_all(self.reader())
        .await?;
        let search = query
            .q
            .as_deref()
            .map(|q| q.trim().to_ascii_lowercase())
            .filter(|q| !q.is_empty());
        let category = query
            .category
            .as_deref()
            .map(str::trim)
            .filter(|c| !c.is_empty());
        let source_filter = query
            .source
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let entries = rows
            .iter()
            .map(entry_from_row)
            .collect::<Result<Vec<_>>>()?;
        let mut best: BTreeMap<String, (bool, usize)> = BTreeMap::new();
        if source_filter.is_none() {
            for entry in &entries {
                if let Some(rank) = duplicate_rank(entry) {
                    best.entry(entry.entry_id.clone())
                        .and_modify(|current| *current = (*current).min(rank))
                        .or_insert(rank);
                }
            }
        }

        let mut filtered: Vec<CatalogEntry> = Vec::new();
        for entry in entries {
            if let Some(rank) = duplicate_rank(&entry)
                && best
                    .get(&entry.entry_id)
                    .is_some_and(|winner| *winner < rank)
            {
                continue;
            }
            if let Some(cat) = category
                && !entry.category.eq_ignore_ascii_case(cat)
            {
                continue;
            }
            if let Some(src) = source_filter
                && entry.source != src
            {
                continue;
            }
            if let Some(term) = &search {
                let matches = entry.name.to_ascii_lowercase().contains(term)
                    || entry.entry_id.to_ascii_lowercase().contains(term)
                    || entry.description.to_ascii_lowercase().contains(term)
                    || entry.category.to_ascii_lowercase().contains(term);
                if !matches {
                    continue;
                }
            }
            filtered.push(entry);
        }
        Ok((filtered, stale))
    }

    pub async fn browse_marketplace(&self, query: &BrowseQuery) -> Result<BrowsePage> {
        let (filtered, stale) = self.matching_entries(query).await?;
        let total = filtered.len();
        let start = query
            .cursor
            .as_deref()
            .and_then(|cursor| {
                filtered
                    .iter()
                    .position(|entry| cursor_key(entry) == cursor)
                    .map(|idx| idx + 1)
            })
            .unwrap_or(0);
        let limit = query.limit.unwrap_or(50).clamp(1, 200);
        let slice: Vec<CatalogEntry> = filtered.into_iter().skip(start).take(limit + 1).collect();
        let has_more = slice.len() > limit;
        let items: Vec<CatalogEntry> = slice.into_iter().take(limit).collect();
        let next_cursor = if has_more {
            items.last().map(cursor_key)
        } else {
            None
        };
        Ok(BrowsePage {
            items,
            next_cursor,
            stale,
            total,
        })
    }

    pub async fn marketplace_sections(&self, per_section: usize) -> Result<SectionsResponse> {
        let per_section = per_section.clamp(1, 50);
        let (mut entries, stale) = self.matching_entries(&BrowseQuery::default()).await?;
        entries.sort_by_key(|entry| entry.source != DEFAULT_CATALOG);
        let mut sections = Vec::new();
        let featured: Vec<CatalogEntry> = entries
            .iter()
            .filter(|entry| entry.featured)
            .cloned()
            .collect();
        if !featured.is_empty() {
            let total = featured.len();
            sections.push(CatalogSection {
                id: "featured".into(),
                label: "Featured".into(),
                items: featured.into_iter().take(per_section).collect(),
                total,
            });
        }
        let mut by_category: BTreeMap<String, Vec<CatalogEntry>> = BTreeMap::new();
        for entry in entries {
            let key = if entry.category.trim().is_empty() {
                "general".to_owned()
            } else {
                entry.category.clone()
            };
            by_category.entry(key).or_default().push(entry);
        }
        for (cat, items) in by_category {
            let total = items.len();
            let label = capitalize(&cat);
            sections.push(CatalogSection {
                id: cat,
                label,
                items: items.into_iter().take(per_section).collect(),
                total,
            });
        }
        Ok(SectionsResponse { sections, stale })
    }
}

fn duplicate_rank(entry: &CatalogEntry) -> Option<(bool, usize)> {
    let priority = DUPLICATE_PRIORITY
        .iter()
        .position(|source| *source == entry.source)?;
    let artifact = entry.payload["artifact_url"].as_str().unwrap_or_default();
    let installable = artifact.starts_with("https://") || Path::new(artifact).is_absolute();
    Some((!installable, priority))
}

fn cursor_key(entry: &CatalogEntry) -> String {
    format!("{}:{}", entry.source, entry.entry_id)
}

fn capitalize(value: &str) -> String {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}
