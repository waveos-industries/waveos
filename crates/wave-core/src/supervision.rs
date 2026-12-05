use crate::{
    Error, Result,
    clock::Clock,
    domain::State,
    runs::{RunOutcome, RunService},
    store::{Store, validate_id},
    workspace::Lock,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    },
    time::Duration,
};

#[derive(Debug, Clone, Copy)]
pub struct Timing {
    pub renew: Duration,
    pub lease: Duration,
    pub silence: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            renew: Duration::from_secs(10),
            lease: Duration::from_secs(60),
            silence: Duration::from_secs(120),
        }
    }
}

#[derive(Clone)]
pub struct LeaseProof {
    pub run_id: String,
    pub owner_id: String,
    pub generation: u64,
    claim_hash: String,
}

impl std::fmt::Debug for LeaseProof {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LeaseProof")
            .field("run_id", &self.run_id)
            .field("owner_id", &self.owner_id)
            .field("generation", &self.generation)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone)]
pub struct LeaseGrant {
    pub proof: LeaseProof,
    pub expires_at: i64,
}

#[derive(Clone)]
pub(crate) struct Fence {
    pub(crate) proof: LeaseProof,
    pub(crate) clock: Arc<dyn Clock>,
}

impl Fence {
    pub(crate) async fn check(&self, connection: &mut sqlx::SqliteConnection) -> Result<()> {
        let held: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM run_leases WHERE run_id = ? AND owner_id = ? \
             AND generation = ? AND claim_hash = ? AND expires_at > ?)",
        )
        .bind(&self.proof.run_id)
        .bind(&self.proof.owner_id)
        .bind(signed(self.proof.generation)?)
        .bind(&self.proof.claim_hash)
        .bind(self.clock.wall_millis())
        .fetch_one(connection)
        .await?;
        if held { Ok(()) } else { Err(lost()) }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LeaseView {
    pub owner_id: String,
    pub generation: u64,
    pub expires_at: i64,
    pub heartbeat_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Health {
    pub provider_event_at: Option<i64>,
    pub warning: Option<String>,
}

#[derive(Clone)]
pub struct LeaseService {
    store: Store,
    clock: Arc<dyn Clock>,
    timing: Timing,
}

impl LeaseService {
    pub fn new(store: Store, clock: Arc<dyn Clock>, timing: Timing) -> Self {
        Self {
            store,
            clock,
            timing,
        }
    }

    pub fn fenced(&self, proof: &LeaseProof) -> Store {
        self.store.fenced(Fence {
            proof: proof.clone(),
            clock: self.clock.clone(),
        })
    }

    pub async fn claim(&self, run_id: &str, owner_id: &str) -> Result<LeaseGrant> {
        validate_id(run_id)?;
        validate_id(owner_id)?;
        let token = crate::security::random_token()?;
        let claim_hash = format!("{:x}", Sha256::digest(token.as_bytes()));
        let mut tx = self.store.begin().await?;
        let now = self.clock.wall_millis();
        let active: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM runs WHERE id = ? AND status = 'active')",
        )
        .bind(run_id)
        .fetch_one(&mut *tx)
        .await?;
        if !active {
            return Err(Error::Conflict(format!("Run {run_id} is not active")));
        }
        let previous = sqlx::query(
            "SELECT generation, expires_at, heartbeat_at FROM run_leases WHERE run_id = ?",
        )
        .bind(run_id)
        .fetch_optional(&mut *tx)
        .await?;
        let mut generation = 1;
        if let Some(row) = previous {
            if now < row.try_get::<i64, _>("heartbeat_at")? {
                return Err(Error::Conflict(
                    "The clock moved backwards; reconcile this run before reclaiming it".into(),
                ));
            }
            if row.try_get::<i64, _>("expires_at")? > now {
                return Err(Error::Conflict(format!(
                    "Run {run_id} already has an owner"
                )));
            }
            generation = row.try_get::<i64, _>("generation")? + 1;
        }
        let expires_at = now.saturating_add(millis(self.timing.lease));
        sqlx::query(
            "INSERT INTO run_leases (run_id, owner_id, generation, claim_hash, expires_at, heartbeat_at) \
             VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT (run_id) DO UPDATE SET \
             owner_id = excluded.owner_id, generation = excluded.generation, \
             claim_hash = excluded.claim_hash, expires_at = excluded.expires_at, \
             heartbeat_at = excluded.heartbeat_at",
        )
        .bind(run_id)
        .bind(owner_id)
        .bind(generation)
        .bind(&claim_hash)
        .bind(expires_at)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        self.store.touch();
        Ok(LeaseGrant {
            proof: LeaseProof {
                run_id: run_id.to_owned(),
                owner_id: owner_id.to_owned(),
                generation: generation.unsigned_abs(),
                claim_hash,
            },
            expires_at,
        })
    }

    pub async fn renew(&self, proof: &LeaseProof) -> Result<LeaseGrant> {
        let now = self.clock.wall_millis();
        let expires_at = now.saturating_add(millis(self.timing.lease));
        let result = sqlx::query(
            "UPDATE run_leases SET expires_at = ?, heartbeat_at = ? WHERE run_id = ? \
             AND owner_id = ? AND generation = ? AND claim_hash = ? AND expires_at > ?",
        )
        .bind(expires_at)
        .bind(now)
        .bind(&proof.run_id)
        .bind(&proof.owner_id)
        .bind(signed(proof.generation)?)
        .bind(&proof.claim_hash)
        .bind(now)
        .execute(self.store.writer())
        .await?;
        if result.rows_affected() != 1 {
            return Err(lost());
        }
        Ok(LeaseGrant {
            proof: proof.clone(),
            expires_at,
        })
    }

    pub async fn authorize(&self, proof: &LeaseProof) -> Result<()> {
        let mut connection = self.store.writer().acquire().await?;
        Fence {
            proof: proof.clone(),
            clock: self.clock.clone(),
        }
        .check(&mut connection)
        .await
    }

    pub async fn release(&self, proof: &LeaseProof) -> Result<()> {
        sqlx::query(
            "DELETE FROM run_leases WHERE run_id = ? AND generation = ? AND claim_hash = ?",
        )
        .bind(&proof.run_id)
        .bind(signed(proof.generation)?)
        .bind(&proof.claim_hash)
        .execute(self.store.writer())
        .await?;
        self.store.touch();
        Ok(())
    }

    pub async fn view(&self, run_id: &str) -> Result<Option<LeaseView>> {
        lease_view(&self.store, run_id).await
    }
}

pub async fn lease_view(store: &Store, run_id: &str) -> Result<Option<LeaseView>> {
    sqlx::query(
        "SELECT owner_id, generation, expires_at, heartbeat_at FROM run_leases WHERE run_id = ?",
    )
    .bind(run_id)
    .fetch_optional(store.reader())
    .await?
    .map(|row| {
        Ok(LeaseView {
            owner_id: row.try_get("owner_id")?,
            generation: row.try_get::<i64, _>("generation")?.unsigned_abs(),
            expires_at: row.try_get("expires_at")?,
            heartbeat_at: row.try_get("heartbeat_at")?,
        })
    })
    .transpose()
}

pub async fn health(store: &Store, run_id: &str) -> Result<Option<Health>> {
    sqlx::query("SELECT provider_event_at, warning FROM run_health WHERE run_id = ?")
        .bind(run_id)
        .fetch_optional(store.reader())
        .await?
        .map(|row| {
            Ok(Health {
                provider_event_at: row.try_get("provider_event_at")?,
                warning: row.try_get("warning")?,
            })
        })
        .transpose()
}

async fn note_health(
    store: &Store,
    run_id: &str,
    provider_event_at: Option<i64>,
    warning: Option<&str>,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO run_health (run_id, provider_event_at, warning) VALUES (?, ?, ?) \
         ON CONFLICT (run_id) DO UPDATE SET \
         provider_event_at = COALESCE(excluded.provider_event_at, provider_event_at), \
         warning = COALESCE(excluded.warning, warning)",
    )
    .bind(run_id)
    .bind(provider_event_at)
    .bind(warning)
    .execute(store.writer())
    .await?;
    Ok(())
}

#[derive(Clone, Default)]
pub(crate) struct Activity(Arc<AtomicI64>);

impl Activity {
    pub(crate) fn observe(&self, clock: &dyn Clock) {
        self.0.store(clock.wall_millis(), Ordering::Relaxed);
    }
}

pub(crate) struct Heartbeat {
    task: tokio::task::JoinHandle<()>,
    lost: tokio::sync::watch::Receiver<bool>,
}

impl Heartbeat {
    pub(crate) fn start(leases: LeaseService, proof: LeaseProof, activity: Activity) -> Self {
        let (sender, lost) = tokio::sync::watch::channel(false);
        let task = tokio::spawn(async move {
            let started = tokio::time::Instant::now();
            let mut ticker = tokio::time::interval(leases.timing.renew);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            let mut last_seen = 0;
            let mut quiet_since = started;
            let mut warned = false;
            loop {
                ticker.tick().await;
                if let Err(error) = leases.renew(&proof).await
                    && error.kind() == crate::ErrorKind::Conflict
                {
                    sender.send_replace(true);
                    break;
                }
                let seen = activity.0.load(Ordering::Relaxed);
                let mut event_at = None;
                if seen != last_seen {
                    last_seen = seen;
                    quiet_since = tokio::time::Instant::now();
                    event_at = Some(seen);
                }
                let silent = !warned && quiet_since.elapsed() >= leases.timing.silence;
                warned |= silent;
                if (event_at.is_some() || silent)
                    && let Err(error) = note_health(
                        &leases.store,
                        &proof.run_id,
                        event_at,
                        silent.then_some(
                            "The provider has been silent; this is a diagnostic, not a failure",
                        ),
                    )
                    .await
                {
                    eprintln!("WaveOS: could not record run health: {error}");
                }
            }
        });
        Self { task, lost }
    }

    pub(crate) async fn lost(&mut self) {
        if self.lost.wait_for(|lost| *lost).await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

impl Drop for Heartbeat {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum RecoveryDecision {
    NotNeeded,
    Held { reason: String },
    Reconciled,
}

pub struct RecoveryService {
    root: PathBuf,
    store: Store,
    clock: Arc<dyn Clock>,
}

impl RecoveryService {
    pub fn new(root: PathBuf, store: Store, clock: Arc<dyn Clock>) -> Self {
        Self { root, store, clock }
    }

    pub async fn reconcile(&self, run_id: &str) -> Result<RecoveryDecision> {
        let run = RunService::new(self.store.clone()).get(run_id).await?;
        if run.outcome.is_some() {
            return Ok(RecoveryDecision::NotNeeded);
        }
        let task_id = run.task_id;
        let lease = lease_view(&self.store, run_id).await?;
        let now = self.clock.wall_millis();
        if lease.as_ref().is_some_and(|lease| now < lease.heartbeat_at) {
            return self
                .hold(
                    run_id,
                    "The clock moved backwards; confirm the worker stopped",
                )
                .await;
        }
        let lock = Lock::acquire(&self.root.join(format!(".waveos/locks/task-{task_id}.lock")));
        let Ok(_lock) = lock else {
            if lease.is_some_and(|lease| lease.expires_at <= now) {
                self.revoke(run_id).await?;
                return self
                    .hold(
                        run_id,
                        "The lease expired but the worker still holds the workspace",
                    )
                    .await;
            }
            return Ok(RecoveryDecision::Held {
                reason: "A worker still owns this task".into(),
            });
        };
        self.revoke(run_id).await?;
        self.settle_interrupted(&task_id).await?;
        Ok(RecoveryDecision::Reconciled)
    }

    pub(crate) async fn settle_interrupted(&self, task_id: &str) -> Result<bool> {
        let task = self.store.get(task_id).await?;
        let runs = RunService::new(self.store.clone());
        let interrupted = runs.active(task_id).await?;
        if task.state.active() {
            self.store.settle_reserved(task_id).await?;
        }
        if let Some(run) = &interrupted {
            let outcome = match task.state {
                State::Done => RunOutcome::Done,
                State::Canceled => RunOutcome::Canceled,
                _ => RunOutcome::Uncertain,
            };
            self.revoke(&run.id).await?;
            runs.finish(&run.id, outcome).await?;
        }
        if task.state.active() {
            self.store
                .transition(
                    task_id,
                    State::NeedsYou,
                    Some(
                        "Interrupted execution recovered; inspect workspace before approving"
                            .into(),
                    ),
                )
                .await?;
        }
        Ok(task.state.active() || interrupted.is_some())
    }

    async fn revoke(&self, run_id: &str) -> Result<()> {
        sqlx::query(
            "UPDATE run_leases SET generation = generation + 1, claim_hash = '', expires_at = 0 \
             WHERE run_id = ? AND claim_hash <> ''",
        )
        .bind(run_id)
        .execute(self.store.writer())
        .await?;
        Ok(())
    }

    async fn hold(&self, run_id: &str, reason: &str) -> Result<RecoveryDecision> {
        note_health(&self.store, run_id, None, Some(reason)).await?;
        self.store.touch();
        Ok(RecoveryDecision::Held {
            reason: reason.to_owned(),
        })
    }
}

fn lost() -> Error {
    Error::Conflict("This worker no longer owns the run".into())
}

fn signed(value: u64) -> Result<i64> {
    i64::try_from(value).map_err(|_| Error::Invalid("Lease generation overflow".into()))
}

fn millis(duration: Duration) -> i64 {
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}
