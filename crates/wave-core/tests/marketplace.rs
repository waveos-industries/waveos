#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use wave_core::{
    marketplace::{BrowseQuery, SourceKind},
    store::Store,
};

#[tokio::test]
async fn v3_and_plugin_sources_paginate_search_and_preserve_cache_when_unavailable() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::open(root.path()).await.unwrap();

    let feed_dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(feed_dir.path().join("v3")).unwrap();
    let feed_file = feed_dir.path().join("v3/extensions.json");
    std::fs::write(
        &feed_file,
        serde_json::json!({
            "manifest_version": 3,
            "entries": [
                {
                    "entry_id": "alpha",
                    "name": "Alpha Docs",
                    "description": "Documentation lookup",
                    "version": "1.0.0",
                    "tier": "official",
                    "x-compozy": {"category": "development", "featured": true}
                },
                {
                    "entry_id": "beta",
                    "name": "Beta Git",
                    "description": "Git workflow helper",
                    "version": "1.2.0",
                    "tier": "community",
                    "x-compozy": {"category": "development", "featured": false}
                },
                {
                    "entry_id": "gamma",
                    "name": "Gamma Metrics",
                    "description": "Observability queries",
                    "version": "0.9.0",
                    "tier": "official",
                    "x-compozy": {"category": "ops", "featured": false}
                }
            ]
        })
        .to_string(),
    )
    .unwrap();

    let plugin_dir = tempfile::tempdir().unwrap();
    std::fs::write(
        plugin_dir.path().join("marketplace.json"),
        serde_json::json!({
            "plugins": [
                {
                    "name": "delta-plugin",
                    "description": "Portable skill pack",
                    "version": "0.1.0",
                    "category": "plugins",
                    "source": "./delta"
                }
            ]
        })
        .to_string(),
    )
    .unwrap();

    assert!(
        store
            .add_marketplace_source("compozy", SourceKind::Custom, "/tmp", true)
            .await
            .is_err()
    );

    store
        .add_marketplace_source(
            "official-feed",
            SourceKind::Feed,
            &format!("file://{}", feed_dir.path().display()),
            true,
        )
        .await
        .unwrap();
    store
        .add_marketplace_source(
            "team-plugins",
            SourceKind::Custom,
            &format!("file://{}", plugin_dir.path().display()),
            true,
        )
        .await
        .unwrap();

    assert!(
        store
            .remove_marketplace_source("official-feed")
            .await
            .is_err()
    );
    assert!(
        store
            .set_marketplace_source_enabled("official-feed", false)
            .await
            .is_err()
    );

    let results = store.refresh_marketplace().await.unwrap();
    assert_eq!(results.len(), 2);
    assert!(results.iter().all(|r| r.ok));

    let page1 = store
        .browse_marketplace(&BrowseQuery {
            limit: Some(2),
            ..BrowseQuery::default()
        })
        .await
        .unwrap();
    assert_eq!(page1.total, 4);
    assert_eq!(page1.items.len(), 2);
    assert!(!page1.stale);
    let cursor = page1.next_cursor.clone().unwrap();

    let page2 = store
        .browse_marketplace(&BrowseQuery {
            limit: Some(2),
            cursor: Some(cursor),
            ..BrowseQuery::default()
        })
        .await
        .unwrap();
    assert_eq!(page2.items.len(), 2);
    assert!(page2.next_cursor.is_none());

    let searched = store
        .browse_marketplace(&BrowseQuery {
            q: Some("observability".into()),
            ..BrowseQuery::default()
        })
        .await
        .unwrap();
    assert_eq!(searched.items.len(), 1);
    assert_eq!(searched.items[0].entry_id, "gamma");

    let sections = store.marketplace_sections(6).await.unwrap();
    assert_eq!(sections.sections[0].id, "featured");
    assert_eq!(sections.sections[0].items.len(), 1);

    std::fs::remove_file(&feed_file).unwrap();
    let failed = store
        .refresh_marketplace_source("official-feed")
        .await
        .unwrap();
    assert!(!failed.ok);
    assert!(failed.stale);
    assert!(failed.error.is_some());

    let cached = store
        .browse_marketplace(&BrowseQuery {
            source: Some("official-feed".into()),
            ..BrowseQuery::default()
        })
        .await
        .unwrap();
    assert!(cached.stale);
    assert_eq!(cached.items.len(), 3);

    store
        .remove_marketplace_source("team-plugins")
        .await
        .unwrap();
    assert_eq!(store.marketplace_sources().await.unwrap().len(), 1);
}

#[tokio::test]
async fn seeds_local_catalog_and_previews_github_package() {
    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let target_catalog = dir.path().join("catalog");
    let target_v3 = target_catalog.join("v3");
    std::fs::create_dir_all(&target_v3).unwrap();
    std::fs::copy(
        repo_root.join("catalog/v3/extensions.json"),
        target_v3.join("extensions.json"),
    )
    .unwrap();
    for pkg in ["github", "linear", "notion"] {
        let target_pkg = target_catalog.join("packages").join(pkg);
        std::fs::create_dir_all(&target_pkg).unwrap();
        std::fs::copy(
            repo_root
                .join("catalog/packages")
                .join(pkg)
                .join("extension.toml"),
            target_pkg.join("extension.toml"),
        )
        .unwrap();
    }

    let store = Store::open(dir.path()).await.unwrap();
    let sources = store.marketplace_sources().await.unwrap();
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].name, "waveos-catalog");
    assert_eq!(sources[0].kind, SourceKind::Feed);
    assert_eq!(sources[0].entries, 19);

    let entry = store
        .marketplace_entry("waveos-catalog", "github")
        .await
        .unwrap();
    let artifact = entry.payload["artifact_url"].as_str().unwrap();
    let preview = wave_core::extensions::lifecycle::preview_install(
        dir.path(),
        &wave_core::extensions::lifecycle::PreviewRequest {
            source: artifact.to_owned(),
            tier: entry.tier,
            expected_digest: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(preview.manifest.name, "github");
    assert_eq!(preview.manifest.mcp_servers.len(), 1);
    assert_eq!(preview.manifest.inputs.len(), 1);
    assert_eq!(
        preview.manifest.inputs[0].default_env.as_deref(),
        Some("GITHUB_PERSONAL_ACCESS_TOKEN")
    );

    let linear = store
        .marketplace_entry("waveos-catalog", "linear")
        .await
        .unwrap();
    let linear_artifact = linear.payload["artifact_url"].as_str().unwrap();
    let linear_preview = wave_core::extensions::lifecycle::preview_install(
        dir.path(),
        &wave_core::extensions::lifecycle::PreviewRequest {
            source: linear_artifact.to_owned(),
            tier: linear.tier,
            expected_digest: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(linear_preview.manifest.name, "linear");
    let auth = linear_preview.manifest.mcp_servers[0]
        .auth
        .as_ref()
        .unwrap();
    assert_eq!(auth.method, "oauth");
    assert_eq!(auth.registration, "dynamic");
}

#[tokio::test]
async fn validates_every_official_catalog_package_and_icon() {
    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let catalog_dir = repo_root.join("catalog");
    let raw = std::fs::read_to_string(catalog_dir.join("v3/extensions.json")).unwrap();
    let doc: serde_json::Value = serde_json::from_str(&raw).unwrap();
    let entries = doc["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 19);

    let mut categories = std::collections::BTreeSet::new();
    for entry in entries {
        let entry_id = entry["entry_id"].as_str().unwrap();
        let artifact = entry["artifact_url"].as_str().unwrap();
        let pkg_dir = catalog_dir.join(artifact);
        assert!(pkg_dir.is_dir(), "missing package dir for {entry_id}");
        let toml_text = std::fs::read_to_string(pkg_dir.join("extension.toml")).unwrap();
        let manifest = wave_core::extensions::wave_format::parse(&pkg_dir, &toml_text).unwrap();
        assert_eq!(manifest.name, entry_id);
        if let Some(icon) = entry.get("icon").and_then(serde_json::Value::as_str) {
            assert!(
                catalog_dir.join(icon).is_file(),
                "missing icon {icon} for {entry_id}"
            );
        }
        if let Some(cat) = entry
            .pointer("/x-compozy/category")
            .and_then(serde_json::Value::as_str)
        {
            categories.insert(cat.to_owned());
        }
    }
    for expected in ["development", "productivity", "data", "research", "finance"] {
        assert!(categories.contains(expected), "missing category {expected}");
    }
}

#[tokio::test]
async fn seeds_preset_marketplaces_and_preserves_user_toggles() {
    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let target_v3 = dir.path().join("catalog/v3");
    std::fs::create_dir_all(&target_v3).unwrap();
    std::fs::copy(
        repo_root.join("catalog/v3/extensions.json"),
        target_v3.join("extensions.json"),
    )
    .unwrap();
    std::fs::copy(
        repo_root.join("catalog/v3/marketplaces.json"),
        target_v3.join("marketplaces.json"),
    )
    .unwrap();

    let store = Store::open(dir.path()).await.unwrap();
    let sources = store.marketplace_sources().await.unwrap();
    assert_eq!(sources.len(), 4);
    let claude = store
        .marketplace_source("claude-plugins-official")
        .await
        .unwrap();
    assert_eq!(claude.kind, SourceKind::Preset);
    assert!(claude.enabled);
    let codex = store.marketplace_source("openai-codex").await.unwrap();
    assert_eq!(codex.kind, SourceKind::Preset);
    assert!(!codex.enabled);

    store
        .set_marketplace_source_enabled("claude-plugins-official", false)
        .await
        .unwrap();
    store
        .set_marketplace_source_enabled("openai-codex", true)
        .await
        .unwrap();
    store.ensure_local_catalog(dir.path()).await.unwrap();

    assert!(
        !store
            .marketplace_source("claude-plugins-official")
            .await
            .unwrap()
            .enabled
    );
    assert!(
        store
            .marketplace_source("openai-codex")
            .await
            .unwrap()
            .enabled
    );

    assert_eq!(
        wave_core::marketplace::source::resolve_remote_url("https://github.com/compozy/plugins")
            .unwrap(),
        "https://raw.githubusercontent.com/compozy/plugins/main/.claude-plugin/marketplace.json"
    );
    assert_eq!(
        wave_core::marketplace::source::resolve_remote_url(
            "github:anthropics/claude-plugins-official"
        )
        .unwrap(),
        "https://raw.githubusercontent.com/anthropics/claude-plugins-official/main/.claude-plugin/marketplace.json"
    );
    assert!(wave_core::marketplace::source::is_safe_icon_file(
        "github.svg"
    ));
    assert!(!wave_core::marketplace::source::is_safe_icon_file(
        "../Cargo.toml"
    ));
    assert!(!wave_core::marketplace::source::is_safe_icon_file(
        "evil.exe"
    ));

    let entry = store
        .marketplace_entry("waveos-catalog", "github")
        .await
        .unwrap();
    assert_eq!(
        entry.payload["icon"].as_str(),
        Some("/api/marketplace/icons/github.svg")
    );
}
