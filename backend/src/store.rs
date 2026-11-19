use crate::{model::Download, settings::Settings};
use anyhow::{Context, Result};
use sqlx::{
    Row, SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqliteSynchronous},
};
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct Store(SqlitePool, PathBuf);
impl Store {
    pub async fn open(path: &Path) -> Result<Self> {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Full);
        let pool = SqlitePool::connect_with(options).await?;
        sqlx::query("CREATE TABLE IF NOT EXISTS jobs (id TEXT PRIMARY KEY, data TEXT NOT NULL)")
            .execute(&pool)
            .await?;
        sqlx::query("CREATE TABLE IF NOT EXISTS settings (id INTEGER PRIMARY KEY CHECK (id = 1), data TEXT NOT NULL)")
            .execute(&pool)
            .await?;
        Ok(Self(
            pool,
            path.parent().unwrap_or(Path::new(".")).join("recovery"),
        ))
    }
    pub fn recovery_directory(&self) -> &Path {
        &self.1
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
    pub async fn load_settings(&self) -> Result<Settings> {
        let data: Option<String> = sqlx::query_scalar("SELECT data FROM settings WHERE id = 1")
            .fetch_optional(&self.0)
            .await?;
        data.map_or_else(
            || Ok(Settings::default()),
            |data| serde_json::from_str(&data).context("Cannot read saved settings"),
        )
    }
    pub async fn save_settings(&self, settings: &Settings) -> Result<()> {
        sqlx::query("INSERT INTO settings(id, data) VALUES(1, ?) ON CONFLICT(id) DO UPDATE SET data = excluded.data")
            .bind(serde_json::to_string(settings)?)
            .execute(&self.0)
            .await?;
        Ok(())
    }
}
