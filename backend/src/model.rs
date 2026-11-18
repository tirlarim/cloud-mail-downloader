use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteFile {
    pub public_id: String,
    pub name: String,
    pub total_bytes: u64,
    pub checksum: String,
    pub kind: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Queued,
    Resolving,
    Downloading,
    RetryWaiting,
    Paused,
    Verifying,
    Repairing,
    Completed,
    Missing,
    Failed,
}

impl Status {
    pub fn busy(self) -> bool {
        matches!(
            self,
            Self::Resolving
                | Self::Downloading
                | Self::RetryWaiting
                | Self::Verifying
                | Self::Repairing
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Download {
    pub id: String,
    #[serde(flatten)]
    pub remote: RemoteFile,
    pub status: Status,
    pub downloaded_bytes: u64,
    pub session_bytes: u64,
    pub bytes_per_second: u64,
    pub active_seconds: f64,
    pub piece_bytes: u64,
    pub completed_pieces: u64,
    pub parallel_connections: u32,
    pub max_connections: u32,
    pub added_at: u64,
    pub downloaded_at: Option<u64>,
    pub verified_at: Option<u64>,
    pub verification_progress: f64,
    pub failure: Option<String>,
    pub error: Option<String>,
    pub save_path: String,
    pub save_directory: String,
    pub comment: String,
    pub attempts: u32,
    pub retry_at: Option<u64>,
    #[serde(default)]
    pub checksum_retries: u32,
    #[serde(default)]
    pub restart_required: bool,
}
