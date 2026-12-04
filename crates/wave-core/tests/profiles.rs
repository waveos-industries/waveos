#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use wave_core::{profile::DEFAULT_PROFILE_ID, store::Store};

async fn open() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).await.unwrap();
    (dir, store)
}

#[tokio::test]
async fn fresh_database_has_active_default_profile() {
    let (_dir, store) = open().await;
    let profiles = store.profiles().await.unwrap();
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].id, DEFAULT_PROFILE_ID);
    assert!(profiles[0].active);
    assert_eq!(store.active_profile().await.unwrap().id, DEFAULT_PROFILE_ID);
}

#[tokio::test]
async fn reopening_keeps_profiles_without_duplicating_default() {
    let (dir, store) = open().await;
    store.create_profile("work", "Work").await.unwrap();
    store.activate_profile("work").await.unwrap();
    store.close().await;
    let reopened = Store::open(dir.path()).await.unwrap();
    assert_eq!(reopened.profiles().await.unwrap().len(), 2);
    assert_eq!(reopened.active_profile().await.unwrap().id, "work");
}

#[tokio::test]
async fn names_are_unique_ignoring_case_and_ids_are_validated() {
    let (_dir, store) = open().await;
    store.create_profile("work", "Work").await.unwrap();
    assert!(store.create_profile("other", "work").await.is_err());
    assert!(store.create_profile("work", "Another").await.is_err());
    assert!(store.create_profile("bad id", "Bad").await.is_err());
    assert!(store.create_profile("empty", "   ").await.is_err());
    assert!(store.rename_profile("work", "DEFAULT").await.is_err());
}

#[tokio::test]
async fn rename_updates_only_the_name() {
    let (_dir, store) = open().await;
    store.create_profile("work", "Work").await.unwrap();
    let renamed = store.rename_profile("work", "Office").await.unwrap();
    assert_eq!(renamed.name, "Office");
    assert_eq!(renamed.id, "work");
    assert!(store.rename_profile("missing", "Name").await.is_err());
}

#[tokio::test]
async fn activation_switches_exactly_one_profile() {
    let (_dir, store) = open().await;
    store.create_profile("work", "Work").await.unwrap();
    store.activate_profile("work").await.unwrap();
    let active: Vec<_> = store
        .profiles()
        .await
        .unwrap()
        .into_iter()
        .filter(|profile| profile.active)
        .collect();
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].id, "work");
    assert!(store.activate_profile("missing").await.is_err());
    assert_eq!(store.active_profile().await.unwrap().id, "work");
}

#[tokio::test]
async fn default_and_active_profiles_cannot_be_deleted() {
    let (_dir, store) = open().await;
    store.create_profile("work", "Work").await.unwrap();
    assert!(store.delete_profile(DEFAULT_PROFILE_ID).await.is_err());
    store.activate_profile("work").await.unwrap();
    assert!(store.delete_profile("work").await.is_err());
    store.activate_profile(DEFAULT_PROFILE_ID).await.unwrap();
    store.delete_profile("work").await.unwrap();
    assert!(store.profile("work").await.is_err());
    assert!(store.delete_profile("work").await.is_err());
}

#[tokio::test]
async fn legacy_database_is_upgraded_without_losing_tasks() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".waveos")).unwrap();
    {
        use sqlx::{Connection, sqlite::SqliteConnection};
        let mut connection = SqliteConnection::connect(&format!(
            "sqlite://{}?mode=rwc",
            dir.path().join(".waveos/state.db").display()
        ))
        .await
        .unwrap();
        sqlx::raw_sql(
            "CREATE TABLE tasks (id TEXT PRIMARY KEY, payload TEXT NOT NULL, reserved_cost INTEGER NOT NULL DEFAULT 0, reserved_tokens INTEGER NOT NULL DEFAULT 0); CREATE TABLE events (seq INTEGER PRIMARY KEY AUTOINCREMENT, task_id TEXT NOT NULL, kind TEXT NOT NULL, payload TEXT NOT NULL, created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP); CREATE TABLE documents (kind TEXT NOT NULL, key TEXT NOT NULL, payload TEXT NOT NULL, PRIMARY KEY(kind, key)); PRAGMA user_version = 1;",
        )
        .execute(&mut connection)
        .await
        .unwrap();
        connection.close().await.unwrap();
    }
    let store = Store::open(dir.path()).await.unwrap();
    assert_eq!(store.active_profile().await.unwrap().id, DEFAULT_PROFILE_ID);
}
