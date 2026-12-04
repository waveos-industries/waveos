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
