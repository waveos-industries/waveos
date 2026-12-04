use crate::{Error, Result};
use sqlx::SqlitePool;

static MIGRATIONS: [&str; 5] = [
    include_str!("migrations/001_base.sql"),
    include_str!("migrations/002_profiles.sql"),
    include_str!("migrations/003_extensions.sql"),
    include_str!("migrations/004_marketplace.sql"),
    include_str!("migrations/005_events_task_index.sql"),
];

pub async fn apply(pool: &SqlitePool) -> Result<()> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let current: i64 = sqlx::query_scalar("PRAGMA user_version")
        .fetch_one(&mut *tx)
        .await?;
    let applied = usize::try_from(current)
        .ok()
        .filter(|applied| *applied <= MIGRATIONS.len())
        .ok_or_else(|| Error::Invalid("Database was created by a newer WaveOS version".into()))?;
    if applied == MIGRATIONS.len() {
        return Ok(());
    }
    for sql in MIGRATIONS.iter().copied().skip(applied) {
        sqlx::query(sql).execute(&mut *tx).await?;
    }
    let pragma = format!("PRAGMA user_version = {}", MIGRATIONS.len());
    sqlx::query(sqlx::AssertSqlSafe(pragma))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}
