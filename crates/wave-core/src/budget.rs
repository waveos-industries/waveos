use crate::{
    Error, Result,
    store::{Store, validate_id},
};
use serde::{Deserialize, Serialize};
use sqlx::{Row, SqliteConnection};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct UsageLimit {
    pub cost_micros: u64,
    pub tokens: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Reservation {
    pub id: String,
    pub account_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Balance {
    pub limit: UsageLimit,
    pub spent: UsageLimit,
    pub reserved: UsageLimit,
    pub available: UsageLimit,
}

#[derive(Clone)]
pub struct BudgetService {
    store: Store,
}

impl BudgetService {
    pub fn new(store: Store) -> Self {
        Self { store }
    }

    pub async fn open(&self, limit: UsageLimit) -> Result<String> {
        let mut tx = self.store.begin().await?;
        let id = open_on(&mut tx, limit).await?;
        tx.commit().await?;
        Ok(id)
    }

    pub async fn link(&self, task_id: &str, account_id: &str) -> Result<()> {
        validate_id(task_id)?;
        sqlx::query("INSERT INTO task_budgets (task_id, account_id) VALUES (?, ?)")
            .bind(task_id)
            .bind(account_id)
            .execute(self.store.writer())
            .await?;
        Ok(())
    }

    pub async fn reserve(
        &self,
        account_id: &str,
        run_id: &str,
        estimate: UsageLimit,
    ) -> Result<Reservation> {
        let mut tx = self.store.begin().await?;
        let id = reserve_on(&mut tx, account_id, run_id, estimate).await?;
        tx.commit().await?;
        self.store.touch();
        Ok(Reservation {
            id,
            account_id: account_id.to_owned(),
        })
    }

    pub async fn settle(&self, reservation_id: &str, actual: UsageLimit) -> Result<()> {
        let result = sqlx::query(
            "UPDATE budget_reservations SET status = 'settled', actual_cost = ?, actual_tokens = ? \
             WHERE id = ? AND status = 'open'",
        )
        .bind(signed(actual.cost_micros)?)
        .bind(signed(actual.tokens)?)
        .bind(reservation_id)
        .execute(self.store.writer())
        .await?;
        if result.rows_affected() != 1 {
            return Err(Error::Conflict("Reservation is already settled".into()));
        }
        self.store.touch();
        Ok(())
    }

    pub async fn balance(&self, account_id: &str) -> Result<Balance> {
        let mut connection = self.store.reader().acquire().await?;
        balance_on(&mut connection, account_id).await
    }
}

pub(crate) async fn open_on(
    connection: &mut SqliteConnection,
    limit: UsageLimit,
) -> Result<String> {
    Ok(sqlx::query_scalar(
        "INSERT INTO budget_accounts (id, cost_limit, token_limit) \
         VALUES ('BUD-' || lower(hex(randomblob(16))), ?, ?) RETURNING id",
    )
    .bind(signed(limit.cost_micros)?)
    .bind(signed(limit.tokens)?)
    .fetch_one(connection)
    .await?)
}

async fn balance_on(connection: &mut SqliteConnection, account_id: &str) -> Result<Balance> {
    let row = sqlx::query(
        "SELECT a.cost_limit, a.token_limit, \
         COALESCE(SUM(CASE WHEN r.status = 'settled' THEN r.actual_cost END), 0) AS spent_cost, \
         COALESCE(SUM(CASE WHEN r.status = 'settled' THEN r.actual_tokens END), 0) AS spent_tokens, \
         COALESCE(SUM(CASE WHEN r.status = 'open' THEN r.cost END), 0) AS reserved_cost, \
         COALESCE(SUM(CASE WHEN r.status = 'open' THEN r.tokens END), 0) AS reserved_tokens \
         FROM budget_accounts a LEFT JOIN budget_reservations r ON r.account_id = a.id \
         WHERE a.id = ? GROUP BY a.id",
    )
    .bind(account_id)
    .fetch_optional(connection)
    .await?
    .ok_or_else(|| Error::NotFound(format!("Unknown budget account: {account_id}")))?;
    let read = |cost: &str, tokens: &str| -> Result<UsageLimit> {
        Ok(UsageLimit {
            cost_micros: row.try_get::<i64, _>(cost)?.unsigned_abs(),
            tokens: row.try_get::<i64, _>(tokens)?.unsigned_abs(),
        })
    };
    let limit = read("cost_limit", "token_limit")?;
    let spent = read("spent_cost", "spent_tokens")?;
    let reserved = read("reserved_cost", "reserved_tokens")?;
    Ok(Balance {
        available: UsageLimit {
            cost_micros: limit
                .cost_micros
                .saturating_sub(spent.cost_micros.saturating_add(reserved.cost_micros)),
            tokens: limit
                .tokens
                .saturating_sub(spent.tokens.saturating_add(reserved.tokens)),
        },
        limit,
        spent,
        reserved,
    })
}

async fn reserve_on(
    connection: &mut SqliteConnection,
    account_id: &str,
    holder: &str,
    estimate: UsageLimit,
) -> Result<String> {
    let balance = balance_on(&mut *connection, account_id).await?;
    if estimate.cost_micros > balance.available.cost_micros
        || estimate.tokens > balance.available.tokens
    {
        return Err(Error::Invalid(
            "Budget exhausted for the parent account".into(),
        ));
    }
    Ok(sqlx::query_scalar(
        "INSERT INTO budget_reservations (id, account_id, holder, cost, tokens) \
         VALUES ('RSV-' || lower(hex(randomblob(16))), ?, ?, ?, ?) RETURNING id",
    )
    .bind(account_id)
    .bind(holder)
    .bind(signed(estimate.cost_micros)?)
    .bind(signed(estimate.tokens)?)
    .fetch_one(connection)
    .await?)
}

pub(crate) async fn reserve_for_task(
    connection: &mut SqliteConnection,
    task_id: &str,
    estimate: UsageLimit,
) -> Result<()> {
    reserve_for_holder(connection, task_id, task_id, estimate).await
}

pub(crate) async fn reserve_for_holder(
    connection: &mut SqliteConnection,
    task_id: &str,
    holder: &str,
    estimate: UsageLimit,
) -> Result<()> {
    let account: Option<String> =
        sqlx::query_scalar("SELECT account_id FROM task_budgets WHERE task_id = ?")
            .bind(task_id)
            .fetch_optional(&mut *connection)
            .await?;
    if let Some(account) = account {
        reserve_on(connection, &account, holder, estimate).await?;
    }
    Ok(())
}

pub(crate) async fn settle_for_task(
    connection: &mut SqliteConnection,
    task_id: &str,
    actual: Option<(i64, i64)>,
) -> Result<()> {
    sqlx::query(
        "UPDATE budget_reservations SET status = 'settled', \
         actual_cost = COALESCE(?, cost), actual_tokens = COALESCE(?, tokens) \
         WHERE holder = ? AND status = 'open'",
    )
    .bind(actual.map(|usage| usage.0))
    .bind(actual.map(|usage| usage.1))
    .bind(task_id)
    .execute(connection)
    .await?;
    Ok(())
}

fn signed(value: u64) -> Result<i64> {
    i64::try_from(value).map_err(|_| Error::Invalid("Budget overflow".into()))
}
