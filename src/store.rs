use crate::model::Download;
use anyhow::{Context, Result};
use sqlx::{
    Row, SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqliteSynchronous},
};
use std::{path::Path, str::FromStr};

#[derive(Clone)]
pub struct Store(SqlitePool);
impl Store {
    pub async fn open(path: &Path) -> Result<Self> {
        let options = SqliteConnectOptions::from_str(&format!("sqlite://{}", path.display()))?
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Full);
        let pool = SqlitePool::connect_with(options).await?;
        sqlx::query("CREATE TABLE IF NOT EXISTS jobs (id TEXT PRIMARY KEY, data TEXT NOT NULL)")
            .execute(&pool)
            .await?;
        Ok(Self(pool))
    }
    pub async fn load(&self) -> Result<Vec<Download>> {
        sqlx::query("SELECT data FROM jobs ORDER BY rowid")
            .fetch_all(&self.0)
            .await?
            .into_iter()
            .map(|row| {
                serde_json::from_str(row.get("data"))
                    .context("Cannot read queue; database has been preserved")
            })
            .collect()
    }
    pub async fn save(&self, job: &Download) -> Result<()> {
        sqlx::query("INSERT INTO jobs(id,data) VALUES(?,?) ON CONFLICT(id) DO UPDATE SET data=excluded.data").bind(&job.id).bind(serde_json::to_string(job)?).execute(&self.0).await?;
        Ok(())
    }
    pub async fn delete(&self, id: &str) -> Result<()> {
        sqlx::query("DELETE FROM jobs WHERE id=?")
            .bind(id)
            .execute(&self.0)
            .await?;
        Ok(())
    }
}
