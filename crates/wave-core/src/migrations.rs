use crate::{Error, Result};
use sqlx::SqlitePool;

static MIGRATIONS: [&str; 20] = [
    include_str!("migrations/001_base.sql"),
    include_str!("migrations/002_profiles.sql"),
    include_str!("migrations/003_extensions.sql"),
    include_str!("migrations/004_marketplace.sql"),
    include_str!("migrations/005_events_task_index.sql"),
    include_str!("migrations/006_runs.sql"),
    include_str!("migrations/007_run_associations.sql"),
    include_str!("migrations/008_sessions.sql"),
    include_str!("migrations/009_agents.sql"),
    include_str!("migrations/010_leases.sql"),
    include_str!("migrations/011_loops.sql"),
    include_str!("migrations/012_connections.sql"),
    include_str!("migrations/013_packages.sql"),
    include_str!("migrations/014_automations.sql"),
    include_str!("migrations/015_delegation.sql"),
    include_str!("migrations/016_instances.sql"),
    include_str!("migrations/017_domain_events.sql"),
    include_str!("migrations/018_session_lineage.sql"),
    include_str!("migrations/019_event_archive.sql"),
    include_str!("migrations/020_queued_messages.sql"),
];

pub(crate) fn supported(version: i64) -> Result<usize> {
    usize::try_from(version)
        .ok()
        .filter(|applied| *applied <= MIGRATIONS.len())
        .ok_or_else(|| {
            Error::Invalid(format!(
                "Database was created by a newer WaveOS version; stop this WaveOS {} process and use the newer wave binary",
                env!("CARGO_PKG_VERSION")
            ))
        })
}

pub async fn apply(pool: &SqlitePool) -> Result<()> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let current: i64 = sqlx::query_scalar("PRAGMA user_version")
        .fetch_one(&mut *tx)
        .await?;
    let applied = supported(current)?;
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
