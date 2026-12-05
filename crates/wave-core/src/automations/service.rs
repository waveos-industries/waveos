use super::{
    delivery::{DeliveryReceipt, DeliveryStatus, VerifiedEvent},
    schedule::Schedule,
};
use crate::{
    Error, Result,
    config::Config,
    domain::{State, Task},
    loops::{LoopPhase, LoopService, LoopStatus},
    redaction::Redactor,
    runs::variant,
    store::{Store, validate_id},
    workspace::Lock,
};
use serde::{Deserialize, Serialize};
use sqlx::{Row, SqliteConnection, sqlite::SqliteRow};
use std::path::PathBuf;

pub const MAX_ATTEMPTS: u32 = 3;
const BACKOFF_SECS: [u64; 2] = [5, 30];
const KIND: &str = "schedules";
const LIMIT_REACHED: &str = "Limite de execuções ou orçamento atingido";
const SELECT_FIRING: &str = "SELECT id, definition_id, source, scheduled_at, missed, status, \
     target_kind, template_id, target_id, reserved, attempts, next_attempt_at, error, started_at, \
     created_at FROM automation_firings";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FiringSource {
    Schedule,
    Event,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FiringStatus {
    Pending,
    Dispatched,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum Target {
    Task(String),
    Loop(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Firing {
    pub id: String,
    pub definition_id: String,
    pub source: FiringSource,
    pub scheduled_at: u64,
    pub missed: u64,
    pub status: FiringStatus,
    pub request_id: String,
    pub target_kind: String,
    pub template_id: String,
    pub target_id: Option<String>,
    pub reserved_micros: u64,
    pub attempts: u32,
    pub next_attempt_at: u64,
    pub error: Option<String>,
    pub started_at: Option<u64>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DispatchResult {
    pub firing: Firing,
    pub target: Target,
}

struct Claim<'a> {
    source: FiringSource,
    delivery_key: &'a str,
    scheduled_at: u64,
    missed: u64,
    cost: u64,
}

#[derive(Clone)]
pub struct AutomationService {
    root: PathBuf,
    store: Store,
}

impl AutomationService {
    pub fn new(root: PathBuf, store: Store) -> Self {
        Self { root, store }
    }

    pub async fn schedules(&self) -> Result<Vec<Schedule>> {
        Ok(self
            .store
            .keyed_documents(KIND)
            .await?
            .iter()
            .filter_map(|(_, payload)| serde_json::from_str(payload).ok())
            .collect())
    }

    pub async fn get(&self, id: &str) -> Result<Schedule> {
        let value = self
            .store
            .document(KIND, id)
            .await?
            .ok_or_else(|| Error::NotFound("Automação não encontrada".into()))?;
        Ok(serde_json::from_value(value)?)
    }

    pub async fn upsert(&self, mut schedule: Schedule, now: u64) -> Result<Schedule> {
        schedule.validate()?;
        self.cost(&schedule).await?;
        let mut tx = self.store.begin().await?;
        schedule.runs = read(&mut tx, &schedule.id)
            .await
            .ok()
            .flatten()
            .map_or(0, |previous| previous.runs);
        schedule.next_run = now.saturating_add(schedule.interval_secs);
        schedule.last_error = None;
        sqlx::query(
            "INSERT INTO documents (kind, key, payload) VALUES (?, ?, ?) \
             ON CONFLICT (kind, key) DO UPDATE SET payload = excluded.payload",
        )
        .bind(KIND)
        .bind(&schedule.id)
        .bind(serde_json::to_string(&schedule)?)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        self.store.touch();
        Ok(schedule)
    }

    pub async fn set_enabled(&self, id: &str, enabled: bool, now: u64) -> Result<()> {
        let mut tx = self.store.begin().await?;
        let mut schedule = read(&mut tx, id)
            .await?
            .ok_or_else(|| Error::NotFound("Automação não encontrada".into()))?;
        schedule.enabled = enabled;
        schedule.next_run = now.saturating_add(schedule.interval_secs);
        write(&mut tx, &schedule).await?;
        tx.commit().await?;
        self.store.touch();
        Ok(())
    }

    pub async fn delete(&self, id: &str) -> Result<()> {
        self.store.delete_document(KIND, id).await?;
        for firing in self.firings(id).await? {
            if firing.status == FiringStatus::Pending {
                self.abandon(&firing, "Automação excluída").await?;
            }
        }
        Ok(())
    }

    pub async fn run_once<F, Launch>(&self, now: u64, launch: F) -> Result<()>
    where
        F: Fn(Target) -> Launch,
        Launch: Future<Output = std::result::Result<(), String>>,
    {
        let locks = self.root.join(".waveos/locks");
        std::fs::create_dir_all(&locks)?;
        let Ok(_lock) = Lock::acquire(&locks.join("scheduler.lock")) else {
            return Ok(());
        };
        self.tick(now).await?;
        for firing in self.pending(now).await? {
            let outcome = match self.dispatch(&firing.id).await {
                Ok(dispatched) => launch(dispatched.target).await,
                Err(error) => Err(self.redact(&error.to_string()).await),
            };
            match outcome {
                Ok(()) => self.started(&firing.id, now).await?,
                Err(error) => {
                    self.dispatch_failed(&firing.id, now, &error).await?;
                }
            }
        }
        Ok(())
    }

    async fn redact(&self, message: &str) -> String {
        let redactor = match Config::load(&self.root) {
            Ok(config) => Redactor::for_config(&config, &self.store).await,
            Err(error) => Err(error),
        };
        redactor.map_or_else(
            |_| "Unable to load the credential redaction policy".into(),
            |redactor| redactor.redact(message),
        )
    }

    pub async fn tick(&self, now: u64) -> Result<Vec<Firing>> {
        let mut fired = Vec::new();
        for (key, payload) in self.store.keyed_documents(KIND).await? {
            let schedule = match serde_json::from_str::<Schedule>(&payload) {
                Ok(schedule) => schedule,
                Err(error) => {
                    self.disable_corrupt(&key, &payload, &error.to_string())
                        .await?;
                    continue;
                }
            };
            if !schedule.enabled || schedule.event.is_some() || schedule.next_run > now {
                continue;
            }
            match self.claim_due(&schedule, now).await {
                Ok(Some(id)) => fired.push(self.firing(&id).await?),
                Ok(None) => {}
                Err(error) => self.postpone(&key, now, &error.to_string()).await?,
            }
        }
        Ok(fired)
    }

    async fn claim_due(&self, seen: &Schedule, now: u64) -> Result<Option<String>> {
        let cost = self.cost(seen).await?;
        let mut tx = self.store.begin().await?;
        let Some(mut schedule) = read(&mut tx, &seen.id).await? else {
            return Ok(None);
        };
        if !schedule.enabled || schedule.next_run != seen.next_run {
            return Ok(None);
        }
        let due = schedule.next_run;
        let claim = Claim {
            source: FiringSource::Schedule,
            delivery_key: "",
            scheduled_at: if due == 0 { now } else { due },
            missed: if due == 0 {
                0
            } else {
                now.saturating_sub(due) / schedule.interval_secs.max(1)
            },
            cost,
        };
        schedule.next_run = now.saturating_add(schedule.interval_secs);
        let id = claim_on(&mut tx, &mut schedule, claim).await?;
        write(&mut tx, &schedule).await?;
        tx.commit().await?;
        self.store.touch();
        Ok(id)
    }

    pub async fn accept(&self, event: VerifiedEvent, now: u64) -> Result<DeliveryReceipt> {
        let seen = self.get(&event.source_id).await?;
        let source = seen
            .event
            .as_ref()
            .ok_or_else(|| Error::NotFound("Automação não aceita eventos".into()))?;
        let wanted = source.events.contains(&event.event);
        let cost = self.cost(&seen).await?;
        let mut tx = self.store.begin().await?;
        let previous: Option<String> = sqlx::query_scalar(
            "SELECT digest FROM event_deliveries WHERE source_id = ? AND delivery_id = ?",
        )
        .bind(&event.source_id)
        .bind(&event.delivery_id)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(digest) = previous {
            drop(tx);
            if digest != event.digest {
                return Err(Error::Conflict(
                    "This delivery ID was already used for a different payload".into(),
                ));
            }
            return self.delivery(&event.source_id, &event.delivery_id).await;
        }
        let mut schedule = read(&mut tx, &event.source_id)
            .await?
            .ok_or_else(|| Error::NotFound("Automação não encontrada".into()))?;
        let (firing, reason) = if !schedule.enabled {
            (None, Some("Automação pausada"))
        } else if !wanted {
            (None, Some("Tipo de evento não selecionado"))
        } else {
            let claim = Claim {
                source: FiringSource::Event,
                delivery_key: &event.delivery_id,
                scheduled_at: now,
                missed: 0,
                cost,
            };
            let firing = claim_on(&mut tx, &mut schedule, claim).await?;
            write(&mut tx, &schedule).await?;
            let reason = firing.is_none().then_some(LIMIT_REACHED);
            (firing, reason)
        };
        sqlx::query(
            "INSERT INTO event_deliveries (source_id, delivery_id, digest, received_at, status, \
             firing_id, reason) VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&event.source_id)
        .bind(&event.delivery_id)
        .bind(&event.digest)
        .bind(signed(now)?)
        .bind(if firing.is_some() {
            "accepted"
        } else {
            "rejected"
        })
        .bind(&firing)
        .bind(reason)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        self.store.touch();
        self.delivery(&event.source_id, &event.delivery_id).await
    }

    async fn delivery(&self, source_id: &str, delivery_id: &str) -> Result<DeliveryReceipt> {
        let row = sqlx::query(
            "SELECT source_id, delivery_id, status, firing_id, reason, received_at \
             FROM event_deliveries WHERE source_id = ? AND delivery_id = ?",
        )
        .bind(source_id)
        .bind(delivery_id)
        .fetch_one(self.store.reader())
        .await?;
        receipt_row(&row)
    }

    pub async fn deliveries(&self, source_id: &str) -> Result<Vec<DeliveryReceipt>> {
        sqlx::query(
            "SELECT source_id, delivery_id, status, firing_id, reason, received_at \
             FROM event_deliveries WHERE source_id = ? ORDER BY rowid DESC LIMIT 100",
        )
        .bind(source_id)
        .fetch_all(self.store.reader())
        .await?
        .iter()
        .map(receipt_row)
        .collect()
    }

    pub async fn firing(&self, id: &str) -> Result<Firing> {
        sqlx::query(sqlx::AssertSqlSafe(format!("{SELECT_FIRING} WHERE id = ?")))
            .bind(id)
            .fetch_optional(self.store.reader())
            .await?
            .as_ref()
            .map(firing_row)
            .transpose()?
            .ok_or_else(|| Error::NotFound(format!("Unknown firing: {id}")))
    }

    pub async fn firings(&self, definition_id: &str) -> Result<Vec<Firing>> {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "{SELECT_FIRING} WHERE definition_id = ? ORDER BY rowid DESC LIMIT 100"
        )))
        .bind(definition_id)
        .fetch_all(self.store.reader())
        .await?
        .iter()
        .map(firing_row)
        .collect()
    }

    pub async fn pending(&self, now: u64) -> Result<Vec<Firing>> {
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "{SELECT_FIRING} WHERE status = 'pending' ORDER BY rowid"
        )))
        .fetch_all(self.store.reader())
        .await?;
        let mut pending = Vec::new();
        for row in &rows {
            let firing = firing_row(row)?;
            if self.already_started(&firing).await? {
                self.started(&firing.id, now).await?;
            } else if firing.next_attempt_at <= now {
                pending.push(firing);
            }
        }
        Ok(pending)
    }

    async fn already_started(&self, firing: &Firing) -> Result<bool> {
        let Some(target) = &firing.target_id else {
            return Ok(false);
        };
        if firing.target_kind == "task" {
            return match self.store.get(target).await {
                Ok(task) => Ok(task.state != State::Planned),
                Err(_) => Ok(false),
            };
        }
        let run = self.loops()?.get(target).await?;
        Ok(run.status != LoopStatus::Running || run.phase != LoopPhase::Baseline)
    }

    pub async fn dispatch(&self, firing_id: &str) -> Result<DispatchResult> {
        validate_id(firing_id)?;
        let firing = self.firing(firing_id).await?;
        if firing.status != FiringStatus::Pending {
            return Err(Error::Conflict("This firing is no longer pending".into()));
        }
        let target = if firing.target_kind == "task" {
            Target::Task(self.child_task(&firing).await?)
        } else {
            let run = self
                .loops()?
                .start(&firing.template_id, &firing.request_id)
                .await?;
            Target::Loop(run.id)
        };
        let id = match &target {
            Target::Task(id) | Target::Loop(id) => id,
        };
        sqlx::query("UPDATE automation_firings SET target_id = ? WHERE id = ?")
            .bind(id)
            .bind(firing_id)
            .execute(self.store.writer())
            .await?;
        Ok(DispatchResult {
            firing: self.firing(firing_id).await?,
            target,
        })
    }

    async fn child_task(&self, firing: &Firing) -> Result<String> {
        let id = format!("AUTO-{}", firing.id);
        if self.store.get(&id).await.is_ok() {
            return Ok(id);
        }
        let template = self.store.get(&firing.template_id).await?;
        let title = self
            .get(&firing.definition_id)
            .await
            .map_or_else(|_| firing.definition_id.clone(), |schedule| schedule.title);
        let mut task = Task::new(
            id.clone(),
            format!(
                "{title} · {}",
                &firing.id[firing.id.len().saturating_sub(6)..]
            ),
            firing.reserved_micros,
            template.token_budget,
        );
        task.prompt = template.prompt;
        task.verify = template.verify;
        task.sections = template.sections;
        task.adrs = template.adrs;
        task.agent = template.agent;
        task.tier = template.tier;
        task.mode = template.mode;
        task.require_red = Some(false);
        self.store.insert(&task).await?;
        Ok(id)
    }

    pub async fn started(&self, firing_id: &str, now: u64) -> Result<()> {
        sqlx::query(
            "UPDATE automation_firings SET status = 'dispatched', started_at = ?, error = NULL \
             WHERE id = ? AND status = 'pending'",
        )
        .bind(signed(now)?)
        .bind(firing_id)
        .execute(self.store.writer())
        .await?;
        self.store.touch();
        Ok(())
    }

    pub async fn dispatch_failed(&self, firing_id: &str, now: u64, error: &str) -> Result<Firing> {
        let firing = self.firing(firing_id).await?;
        if firing.status != FiringStatus::Pending {
            return Ok(firing);
        }
        let attempts = (firing.attempts + 1).min(MAX_ATTEMPTS);
        let wait = BACKOFF_SECS
            .get(attempts.saturating_sub(1) as usize)
            .copied()
            .unwrap_or_default();
        sqlx::query(
            "UPDATE automation_firings SET attempts = ?, next_attempt_at = ?, error = ? \
             WHERE id = ? AND status = 'pending'",
        )
        .bind(attempts)
        .bind(signed(now.saturating_add(wait))?)
        .bind(error)
        .bind(firing_id)
        .execute(self.store.writer())
        .await?;
        if attempts >= MAX_ATTEMPTS {
            self.abandon(&firing, error).await?;
        } else {
            self.note(&firing.definition_id, error).await?;
        }
        self.firing(firing_id).await
    }

    async fn abandon(&self, firing: &Firing, error: &str) -> Result<()> {
        if let Some(target) = &firing.target_id {
            if firing.target_kind == "loop" {
                self.loops()?.cancel(target).await?;
            } else if self
                .store
                .get(target)
                .await
                .is_ok_and(|task| task.state == State::Planned)
            {
                self.store.delete_task(target).await?;
            }
        }
        let mut tx = self.store.begin().await?;
        let changed = sqlx::query(
            "UPDATE automation_firings SET status = 'failed', error = ? \
             WHERE id = ? AND status = 'pending'",
        )
        .bind(error)
        .bind(&firing.id)
        .execute(&mut *tx)
        .await?;
        if changed.rows_affected() == 1
            && let Some(mut schedule) = read(&mut tx, &firing.definition_id).await?
        {
            if schedule.runs >= schedule.max_runs {
                schedule.enabled = true;
            }
            schedule.runs = schedule.runs.saturating_sub(1);
            schedule.remaining_micros = schedule
                .remaining_micros
                .saturating_add(firing.reserved_micros);
            schedule.last_error = Some(error.to_owned());
            write(&mut tx, &schedule).await?;
        }
        tx.commit().await?;
        self.store.touch();
        Ok(())
    }

    async fn note(&self, id: &str, error: &str) -> Result<()> {
        let mut tx = self.store.begin().await?;
        if let Some(mut schedule) = read(&mut tx, id).await? {
            schedule.last_error = Some(error.to_owned());
            write(&mut tx, &schedule).await?;
        }
        tx.commit().await?;
        self.store.touch();
        Ok(())
    }

    async fn postpone(&self, key: &str, now: u64, error: &str) -> Result<()> {
        let Some(mut value) = self.store.document(KIND, key).await? else {
            return Ok(());
        };
        let interval = value["interval_secs"].as_u64().unwrap_or(60);
        value["last_error"] = error.into();
        value["next_run"] = now.saturating_add(interval).into();
        self.store.put_document(KIND, key, &value).await
    }

    async fn disable_corrupt(&self, key: &str, payload: &str, error: &str) -> Result<()> {
        let message = format!("Automação inválida: {error}");
        let value = match serde_json::from_str::<serde_json::Value>(payload) {
            Ok(serde_json::Value::Object(mut object)) => {
                object.insert("enabled".into(), false.into());
                object.insert("last_error".into(), message.into());
                serde_json::Value::Object(object)
            }
            _ => serde_json::json!({"id":key,"enabled":false,"last_error":message}),
        };
        self.store.put_document(KIND, key, &value).await
    }

    fn loops(&self) -> Result<LoopService> {
        Ok(LoopService::new(
            self.root.clone(),
            Config::load(&self.root)?,
            self.store.clone(),
        ))
    }

    async fn cost(&self, schedule: &Schedule) -> Result<u64> {
        match &schedule.loop_id {
            Some(id) => Ok(self
                .loops()?
                .definition(id)
                .await?
                .definition
                .cost_ceiling_micros),
            None => {
                let template = self.store.get(&schedule.task_id).await?;
                if template.verify.is_empty() {
                    return Err(Error::Invalid(
                        "A tarefa modelo precisa de verificação".into(),
                    ));
                }
                Ok(template.cost_ceiling_micros)
            }
        }
    }
}

async fn claim_on(
    connection: &mut SqliteConnection,
    schedule: &mut Schedule,
    claim: Claim<'_>,
) -> Result<Option<String>> {
    if schedule.runs >= schedule.max_runs || schedule.remaining_micros < claim.cost {
        schedule.enabled = false;
        schedule.last_error = Some(LIMIT_REACHED.into());
        return Ok(None);
    }
    schedule.runs += 1;
    schedule.remaining_micros -= claim.cost;
    schedule.last_error = None;
    if schedule.runs >= schedule.max_runs {
        schedule.enabled = false;
    }
    let (kind, template) = match &schedule.loop_id {
        Some(id) => ("loop", id.as_str()),
        None => ("task", schedule.task_id.as_str()),
    };
    let id = sqlx::query_scalar(
        "INSERT INTO automation_firings (id, definition_id, source, delivery_key, scheduled_at, \
         missed, status, target_kind, template_id, reserved) \
         VALUES ('FIRE-' || lower(hex(randomblob(16))), ?, ?, ?, ?, ?, 'pending', ?, ?, ?) \
         RETURNING id",
    )
    .bind(&schedule.id)
    .bind(match claim.source {
        FiringSource::Schedule => "schedule",
        FiringSource::Event => "event",
    })
    .bind(claim.delivery_key)
    .bind(signed(claim.scheduled_at)?)
    .bind(signed(claim.missed)?)
    .bind(kind)
    .bind(template)
    .bind(signed(claim.cost)?)
    .fetch_one(connection)
    .await?;
    Ok(Some(id))
}

async fn read(connection: &mut SqliteConnection, id: &str) -> Result<Option<Schedule>> {
    let payload: Option<String> =
        sqlx::query_scalar("SELECT payload FROM documents WHERE kind = ? AND key = ?")
            .bind(KIND)
            .bind(id)
            .fetch_optional(connection)
            .await?;
    Ok(payload
        .map(|payload| serde_json::from_str(&payload))
        .transpose()?)
}

async fn write(connection: &mut SqliteConnection, schedule: &Schedule) -> Result<()> {
    sqlx::query("UPDATE documents SET payload = ? WHERE kind = ? AND key = ?")
        .bind(serde_json::to_string(schedule)?)
        .bind(KIND)
        .bind(&schedule.id)
        .execute(connection)
        .await?;
    Ok(())
}

fn signed(value: u64) -> Result<i64> {
    i64::try_from(value).map_err(|_| Error::Invalid("Timestamp or amount overflow".into()))
}

fn firing_row(row: &SqliteRow) -> Result<Firing> {
    let id: String = row.try_get("id")?;
    Ok(Firing {
        request_id: id.clone(),
        id,
        definition_id: row.try_get("definition_id")?,
        source: variant(row.try_get("source")?)?,
        scheduled_at: row.try_get::<i64, _>("scheduled_at")?.unsigned_abs(),
        missed: row.try_get::<i64, _>("missed")?.unsigned_abs(),
        status: variant(row.try_get("status")?)?,
        target_kind: row.try_get("target_kind")?,
        template_id: row.try_get("template_id")?,
        target_id: row.try_get("target_id")?,
        reserved_micros: row.try_get::<i64, _>("reserved")?.unsigned_abs(),
        attempts: row.try_get("attempts")?,
        next_attempt_at: row.try_get::<i64, _>("next_attempt_at")?.unsigned_abs(),
        error: row.try_get("error")?,
        started_at: row
            .try_get::<Option<i64>, _>("started_at")?
            .map(i64::unsigned_abs),
        created_at: row.try_get("created_at")?,
    })
}

fn receipt_row(row: &SqliteRow) -> Result<DeliveryReceipt> {
    Ok(DeliveryReceipt {
        source_id: row.try_get("source_id")?,
        delivery_id: row.try_get("delivery_id")?,
        status: variant::<DeliveryStatus>(row.try_get("status")?)?,
        firing_id: row.try_get("firing_id")?,
        reason: row.try_get("reason")?,
        received_at: row.try_get::<i64, _>("received_at")?.unsigned_abs(),
    })
}
