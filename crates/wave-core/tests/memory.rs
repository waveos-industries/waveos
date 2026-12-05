#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use wave_core::{
    ErrorKind,
    config::Config,
    memory::{MemoryScope, MemoryService, NoteInput},
    store::Store,
};

fn note(id: &str, content: &str, selected: bool) -> NoteInput {
    NoteInput {
        id: id.into(),
        content: content.into(),
        author: "user".into(),
        source_run_id: None,
        selected,
    }
}

#[tokio::test]
async fn notes_are_explicit_scoped_revisioned_and_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).await.unwrap();
    store.create_profile("work", "Work").await.unwrap();
    let memory = MemoryService::new(Config::default(), store.clone());
    let mine = MemoryScope::project("default");
    let other = MemoryScope::project("work");
    assert!(memory.list(&mine).await.unwrap().is_empty());
    let first = memory
        .put(&mine, note("style", "prefer small steps", true), None)
        .await
        .unwrap();
    assert_eq!((first.revision, first.author.as_str()), (1, "user"));
    assert!(memory.history(&other, "style").await.is_err());
    assert!(memory.list(&other).await.unwrap().is_empty());
    assert!(memory.context(&other).await.unwrap().is_empty());
    let stale = memory
        .put(&mine, note("style", "changed", true), None)
        .await
        .unwrap_err();
    assert_eq!(stale.kind(), ErrorKind::Conflict);
    assert!(memory.context(&mine).await.unwrap().contains("small steps"));

    assert!(
        memory
            .put(&mine, note("huge", &"x".repeat(8_193), false), None)
            .await
            .is_err()
    );
    let half = "y".repeat(8_192);
    memory
        .put(&mine, note("a", &half, true), None)
        .await
        .unwrap();
    let full = memory
        .put(&mine, note("b", &half, true), None)
        .await
        .unwrap_err();
    assert!(full.to_string().contains("16"), "{full}");
    memory
        .put(&mine, note("b", &half, false), None)
        .await
        .unwrap();

    memory.delete(&mine, "style", 1).await.unwrap();
    assert!(!memory.context(&mine).await.unwrap().contains("small steps"));
    assert_eq!(memory.history(&mine, "style").await.unwrap().len(), 2);
    assert!(
        memory
            .list(&mine)
            .await
            .unwrap()
            .iter()
            .all(|entry| entry.id != "style")
    );
}
