use crate::{
    Error, Result,
    store::{Store, validate_id},
};
use serde::{Deserialize, Serialize};
use sqlx::Row;

pub const DEFAULT_PROFILE_ID: &str = "default";
const MAX_NAME_CHARS: usize = 80;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub active: bool,
    pub created_at: String,
    pub updated_at: String,
}

fn from_row(row: &sqlx::sqlite::SqliteRow) -> Result<Profile> {
    Ok(Profile {
        id: row.try_get("id")?,
        name: row.try_get("name")?,
        active: row.try_get::<i64, _>("active")? == 1,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

fn clean_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty()
        || name.chars().count() > MAX_NAME_CHARS
        || name.chars().any(char::is_control)
    {
        return Err(Error::Invalid(format!(
            "Profile name must have 1 to {MAX_NAME_CHARS} printable characters"
        )));
    }
    Ok(name.to_owned())
}

fn conflict(error: sqlx::Error, id: &str, name: &str) -> Error {
    match &error {
        sqlx::Error::Database(database) if database.is_unique_violation() => Error::Conflict(
            format!("A profile with id {id} or name {name} already exists"),
        ),
        _ => Error::Database(error),
    }
}

impl Store {
    pub async fn profiles(&self) -> Result<Vec<Profile>> {
        sqlx::query("SELECT id, name, active, created_at, updated_at FROM profiles ORDER BY name COLLATE NOCASE")
            .fetch_all(self.reader())
            .await?
            .iter()
            .map(from_row)
            .collect()
    }

    pub async fn profile(&self, id: &str) -> Result<Profile> {
        sqlx::query("SELECT id, name, active, created_at, updated_at FROM profiles WHERE id = ?")
            .bind(id)
            .fetch_optional(self.reader())
            .await?
            .as_ref()
            .map(from_row)
            .transpose()?
            .ok_or_else(|| Error::NotFound(format!("Unknown profile: {id}")))
    }

    pub async fn active_profile(&self) -> Result<Profile> {
        sqlx::query(
            "SELECT id, name, active, created_at, updated_at FROM profiles WHERE active = 1",
        )
        .fetch_one(self.reader())
        .await
        .map_err(Error::from)
        .and_then(|row| from_row(&row))
    }

    pub async fn create_profile(&self, id: &str, name: &str) -> Result<Profile> {
        validate_id(id)?;
        let name = clean_name(name)?;
        sqlx::query("INSERT INTO profiles (id, name) VALUES (?, ?)")
            .bind(id)
            .bind(&name)
            .execute(self.writer())
            .await
            .map_err(|error| conflict(error, id, &name))?;
        self.touch();
        self.profile(id).await
    }

    pub async fn rename_profile(&self, id: &str, name: &str) -> Result<Profile> {
        let name = clean_name(name)?;
        let result = sqlx::query(
            "UPDATE profiles SET name = ?, updated_at = CURRENT_TIMESTAMP WHERE id = ?",
        )
        .bind(&name)
        .bind(id)
        .execute(self.writer())
        .await
        .map_err(|error| conflict(error, id, &name))?;
        if result.rows_affected() != 1 {
            return Err(Error::NotFound(format!("Unknown profile: {id}")));
        }
        self.touch();
        self.profile(id).await
    }

    pub async fn activate_profile(&self, id: &str) -> Result<Profile> {
        let mut tx = self.writer().begin().await?;
        let exists: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM profiles WHERE id = ?")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
        if exists != 1 {
            return Err(Error::NotFound(format!("Unknown profile: {id}")));
        }
        sqlx::query(
            "UPDATE profiles SET active = 0, updated_at = CURRENT_TIMESTAMP WHERE active = 1 AND id <> ?",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE profiles SET active = 1, updated_at = CURRENT_TIMESTAMP WHERE id = ? AND active = 0",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        self.touch();
        self.profile(id).await
    }

    pub async fn delete_profile(&self, id: &str) -> Result<()> {
        if id == DEFAULT_PROFILE_ID {
            return Err(Error::Invalid(
                "The default profile cannot be deleted".into(),
            ));
        }
        let profile = self.profile(id).await?;
        if profile.active {
            return Err(Error::Invalid(
                "Activate another profile before deleting the active one".into(),
            ));
        }
        sqlx::query("DELETE FROM profiles WHERE id = ? AND active = 0")
            .bind(id)
            .execute(self.writer())
            .await?;
        self.touch();
        Ok(())
    }
}
