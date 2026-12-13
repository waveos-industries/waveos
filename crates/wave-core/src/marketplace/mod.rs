pub mod service;
pub mod source;

use crate::{Error, Result, extensions::trust::Tier};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const DEFAULT_CATALOG_URL: &str =
    "https://raw.githubusercontent.com/waveos-industries/waveos/main/catalog/v3/feed.json";
pub const DEFAULT_TTL_SECS: i64 = 900;
pub const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_ERROR_BYTES: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    Feed,
    Preset,
    Custom,
}

impl SourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Feed => "feed",
            Self::Preset => "preset",
            Self::Custom => "custom",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "feed" => Ok(Self::Feed),
            "preset" => Ok(Self::Preset),
            "custom" => Ok(Self::Custom),
            other => Err(Error::Invalid(format!("Unknown source kind: {other}"))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketplaceSource {
    pub name: String,
    pub kind: SourceKind,
    pub location: String,
    pub enabled: bool,
    pub created_at: String,
    pub fetched_at: i64,
    pub stale: bool,
    pub last_error: String,
    pub error_class: String,
    pub document_digest: String,
    pub entries: i64,
    pub generation: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogEntry {
    pub source: String,
    pub entry_id: String,
    pub name: String,
    pub description: String,
    pub version: String,
    pub tier: Tier,
    pub category: String,
    pub featured: bool,
    pub digest_sha256: String,
    pub payload: Value,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BrowseQuery {
    pub q: Option<String>,
    pub category: Option<String>,
    pub source: Option<String>,
    pub limit: Option<usize>,
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowsePage {
    pub items: Vec<CatalogEntry>,
    pub next_cursor: Option<String>,
    pub stale: bool,
    pub total: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogSection {
    pub id: String,
    pub label: String,
    pub items: Vec<CatalogEntry>,
    pub total: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SectionsResponse {
    pub sections: Vec<CatalogSection>,
    pub stale: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefreshResult {
    pub source: String,
    pub ok: bool,
    pub entries: usize,
    pub stale: bool,
    pub error: Option<String>,
    pub error_class: Option<String>,
}
