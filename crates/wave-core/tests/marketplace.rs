#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use wave_core::{
    marketplace::{BrowseQuery, DEFAULT_CATALOG_URL, SourceKind},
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

    for name in ["official-feed", "team-plugins"] {
        assert!(store.refresh_marketplace_source(name).await.unwrap().ok);
    }

    let page1 = store
        .browse_marketplace(&BrowseQuery {
            limit: Some(2),
            ..BrowseQuery::default()
        })
        .await
        .unwrap();
    assert_eq!(page1.total, 4);
    assert_eq!(page1.items.len(), 2);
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
    let left = store.marketplace_sources().await.unwrap();
    assert!(left.iter().all(|source| source.name != "team-plugins"));
}

#[tokio::test]
async fn local_feed_resolves_packages_and_icons() {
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
    store
        .add_marketplace_source(
            "local-copy",
            SourceKind::Custom,
            &target_catalog.to_string_lossy(),
            true,
        )
        .await
        .unwrap();
    let refreshed = store
        .refresh_marketplace_source("local-copy")
        .await
        .unwrap();
    assert_eq!(refreshed.entries, 19);

    let entry = store
        .marketplace_entry("local-copy", "github")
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
    assert_eq!(
        entry.payload["icon"].as_str(),
        Some("/api/marketplace/icons/github.svg")
    );
    assert_eq!(preview.manifest.name, "github");
    assert_eq!(preview.manifest.mcp_servers.len(), 1);
    assert_eq!(preview.manifest.inputs.len(), 1);
    assert_eq!(
        preview.manifest.inputs[0].default_env.as_deref(),
        Some("GITHUB_PERSONAL_ACCESS_TOKEN")
    );

    let linear = store
        .marketplace_entry("local-copy", "linear")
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
    let dir = tempfile::tempdir().unwrap();

    let store = Store::open(dir.path()).await.unwrap();
    let sources = store.marketplace_sources().await.unwrap();
    assert_eq!(sources.len(), 3);
    let own = store.marketplace_source("waveos-plugins").await.unwrap();
    assert_eq!(own.kind, SourceKind::Preset);
    assert!(own.enabled);
    let codex = store.marketplace_source("openai-codex").await.unwrap();
    assert_eq!(codex.kind, SourceKind::Preset);
    assert!(!codex.enabled);

    store
        .set_marketplace_source_enabled("waveos-plugins", false)
        .await
        .unwrap();
    store
        .set_marketplace_source_enabled("openai-codex", true)
        .await
        .unwrap();
    store.ensure_builtin_marketplaces().await.unwrap();

    assert!(
        !store
            .marketplace_source("waveos-plugins")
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

    let database = sqlx::SqlitePool::connect_with(
        sqlx::sqlite::SqliteConnectOptions::new().filename(dir.path().join(".waveos/state.db")),
    )
    .await
    .unwrap();
    for (name, kind) in [
        ("claude-plugins-official", "preset"),
        ("compozy-plugins", "custom"),
    ] {
        sqlx::query("INSERT INTO marketplace_sources (name, kind, location) VALUES (?, ?, ?)")
            .bind(name)
            .bind(kind)
            .bind("https://github.com/example/plugins")
            .execute(&database)
            .await
            .unwrap();
    }
    database.close().await;
    store.ensure_builtin_marketplaces().await.unwrap();
    assert!(
        store
            .marketplace_source("claude-plugins-official")
            .await
            .is_err()
    );
    assert!(store.marketplace_source("compozy-plugins").await.is_ok());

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
}

#[tokio::test]
async fn builtin_catalog_is_available_in_any_project() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).await.unwrap();

    let source = store.marketplace_source("waveos-catalog").await.unwrap();
    assert_eq!(source.location, DEFAULT_CATALOG_URL);
    assert_eq!(source.kind, SourceKind::Feed);
    assert!(source.enabled);
    assert_eq!(store.marketplace_sources().await.unwrap().len(), 3);

    let database = sqlx::SqlitePool::connect_with(
        sqlx::sqlite::SqliteConnectOptions::new().filename(dir.path().join(".waveos/state.db")),
    )
    .await
    .unwrap();
    sqlx::query("UPDATE marketplace_sources SET location = '/old' WHERE name = 'waveos-catalog'")
        .execute(&database)
        .await
        .unwrap();
    database.close().await;
    store.ensure_builtin_marketplaces().await.unwrap();

    let moved = store.marketplace_source("waveos-catalog").await.unwrap();
    assert_eq!(moved.location, DEFAULT_CATALOG_URL);
}

#[tokio::test]
async fn published_artifacts_pass_the_installer() {
    let catalog = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../catalog");
    let bytes = std::fs::read(catalog.join("v3/feed.json")).unwrap();
    let feed: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let root = tempfile::tempdir().unwrap();

    for entry in feed["entries"].as_array().unwrap() {
        let id = entry["entry_id"].as_str().unwrap();
        let version = entry["version"].as_str().unwrap();
        let artifact = catalog.join(format!("artifacts/{id}-v{version}.tar.gz"));
        let preview = wave_core::extensions::lifecycle::preview_install(
            root.path(),
            &wave_core::extensions::lifecycle::PreviewRequest {
                source: artifact.to_string_lossy().into_owned(),
                tier: wave_core::extensions::trust::Tier::Official,
                expected_digest: entry["digest_sha256"].as_str().map(str::to_owned),
            },
        )
        .await
        .unwrap();
        assert_eq!(preview.manifest.name, id);
    }
}

#[tokio::test]
async fn combined_view_keeps_the_best_installable_copy() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).await.unwrap();
    let database = sqlx::SqlitePool::connect_with(
        sqlx::sqlite::SqliteConnectOptions::new().filename(dir.path().join(".waveos/state.db")),
    )
    .await
    .unwrap();
    let feeds = tempfile::tempdir().unwrap();
    for (source, names) in [
        (
            "waveos-catalog",
            vec![("airtable", true), ("amplitude", false)],
        ),
        (
            "waveos-plugins",
            vec![("airtable", true), ("amplitude", true), ("canva", false)],
        ),
    ] {
        let plugins: Vec<_> = names
            .iter()
            .map(|(name, installable)| {
                let origin = if *installable {
                    format!("https://plugins.example/{name}.tar.gz")
                } else {
                    String::new()
                };
                serde_json::json!({"name": name, "source": origin})
            })
            .collect();
        let file = feeds.path().join(format!("{source}.json"));
        std::fs::write(&file, serde_json::json!({"plugins": plugins}).to_string()).unwrap();
        sqlx::query("UPDATE marketplace_sources SET location = ? WHERE name = ?")
            .bind(file.to_string_lossy().into_owned())
            .bind(source)
            .execute(&database)
            .await
            .unwrap();
        assert!(store.refresh_marketplace_source(source).await.unwrap().ok);
    }
    database.close().await;

    let listed = |source: Option<&str>| {
        let store = store.clone();
        let query = BrowseQuery {
            source: source.map(str::to_owned),
            ..BrowseQuery::default()
        };
        async move {
            let page = store.browse_marketplace(&query).await.unwrap();
            page.items
                .into_iter()
                .map(|entry| format!("{}/{}", entry.source, entry.entry_id))
                .collect::<Vec<_>>()
        }
    };

    assert_eq!(
        listed(None).await,
        [
            "waveos-catalog/airtable",
            "waveos-plugins/amplitude",
            "waveos-plugins/canva"
        ]
    );
    assert_eq!(listed(Some("waveos-plugins")).await.len(), 3);

    store
        .set_marketplace_source_enabled("waveos-plugins", false)
        .await
        .unwrap();
    assert_eq!(
        listed(None).await,
        ["waveos-catalog/airtable", "waveos-catalog/amplitude"]
    );
}

#[tokio::test]
async fn sections_count_every_entry_and_list_official_connectors_first() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).await.unwrap();
    let database = sqlx::SqlitePool::connect_with(
        sqlx::sqlite::SqliteConnectOptions::new().filename(dir.path().join(".waveos/state.db")),
    )
    .await
    .unwrap();
    let feeds = tempfile::tempdir().unwrap();
    let many: Vec<String> = (0..205).map(|index| format!("plugin-{index:03}")).collect();
    for (source, names) in [
        ("waveos-catalog", vec!["zzz-official".to_owned()]),
        ("waveos-plugins", many),
    ] {
        let plugins: Vec<_> = names
            .iter()
            .map(|name| serde_json::json!({"name": name}))
            .collect();
        let file = feeds.path().join(format!("{source}.json"));
        std::fs::write(&file, serde_json::json!({"plugins": plugins}).to_string()).unwrap();
        sqlx::query("UPDATE marketplace_sources SET location = ? WHERE name = ?")
            .bind(file.to_string_lossy().into_owned())
            .bind(source)
            .execute(&database)
            .await
            .unwrap();
        assert!(store.refresh_marketplace_source(source).await.unwrap().ok);
    }
    database.close().await;

    let sections = store.marketplace_sections(6).await.unwrap().sections;
    assert_eq!(sections.len(), 1);
    assert_eq!(sections[0].total, 206);
    assert_eq!(sections[0].items[0].entry_id, "zzz-official");
}

#[tokio::test]
async fn own_plugin_source_keeps_digests_and_display_names() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).await.unwrap();
    let own = store.marketplace_source("waveos-plugins").await.unwrap();
    assert_eq!(own.kind, SourceKind::Preset);
    assert!(own.enabled);
    assert_eq!(
        own.location,
        "https://raw.githubusercontent.com/waveos-industries/plugins/main/marketplace.json"
    );

    let database = sqlx::SqlitePool::connect_with(
        sqlx::sqlite::SqliteConnectOptions::new().filename(dir.path().join(".waveos/state.db")),
    )
    .await
    .unwrap();
    let feeds = tempfile::tempdir().unwrap();
    for source in ["waveos-plugins"] {
        let file = feeds.path().join(format!("{source}.json"));
        let plugin = serde_json::json!({
            "name": "tool",
            "displayName": "My Tool",
            "source": "https://plugins.example/tool.tar.gz",
            "digest_sha256": "a".repeat(64),
        });
        std::fs::write(&file, serde_json::json!({"plugins": [plugin]}).to_string()).unwrap();
        sqlx::query("UPDATE marketplace_sources SET location = ? WHERE name = ?")
            .bind(file.to_string_lossy().into_owned())
            .bind(source)
            .execute(&database)
            .await
            .unwrap();
        assert!(store.refresh_marketplace_source(source).await.unwrap().ok);
    }
    database.close().await;

    let page = store
        .browse_marketplace(&BrowseQuery::default())
        .await
        .unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].source, "waveos-plugins");
    assert_eq!(page.items[0].entry_id, "tool");
    assert_eq!(page.items[0].name, "My Tool");
    assert_eq!(page.items[0].digest_sha256, "a".repeat(64));
}
