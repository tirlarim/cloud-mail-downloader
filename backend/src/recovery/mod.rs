//! Recover checksum failures using validated bounded-range replacements.

use crate::{checksum, files, model::Download, provider::Provider};
use anyhow::{Context, Result, bail, ensure};
use fs2::FileExt as LockExt;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, FileExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

mod scan;
pub use scan::{DUPLICATE_BYTES, PROGRESS_MAX};
use scan::{MAX_RANGE, Region, scan};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Repaired { regions: usize, bytes: usize },
    Unavailable,
}

#[derive(Clone, Debug)]
struct Patch {
    start: u64,
    original: Vec<u8>,
    replacement: Vec<u8>,
}
impl Patch {
    fn end(&self) -> u64 {
        self.start + self.original.len() as u64
    }
}

#[derive(PartialEq, Eq)]
struct Snapshot {
    device: u64,
    inode: u64,
    size: u64,
    modified: (i64, i64),
    changed: (i64, i64),
    links: u64,
}
impl Snapshot {
    fn read(file: &File) -> Result<Self> {
        let m = file.metadata()?;
        ensure!(
            m.is_file() && m.nlink() == 1,
            "Recovery requires a private staging file"
        );
        Ok(Self {
            device: m.dev(),
            inode: m.ino(),
            size: m.len(),
            modified: (m.mtime(), m.mtime_nsec()),
            changed: (m.ctime(), m.ctime_nsec()),
            links: m.nlink(),
        })
    }
    fn unchanged(&self, file: &File) -> Result<()> {
        ensure!(
            *self == Self::read(file)?,
            "Staging file changed during recovery"
        );
        Ok(())
    }
}

pub(crate) async fn attempt(
    job: Download,
    provider: Provider,
    backup_root: PathBuf,
    cancel: CancellationToken,
    progress: Arc<AtomicU64>,
) -> Result<Outcome> {
    attempt_inner(job, provider, backup_root, cancel, progress, None).await
}

#[cfg(test)]
pub(crate) async fn attempt_with_sources(
    job: Download,
    provider: Provider,
    backup_root: PathBuf,
    cancel: CancellationToken,
    progress: Arc<AtomicU64>,
    sources: Vec<String>,
) -> Result<Outcome> {
    attempt_inner(job, provider, backup_root, cancel, progress, Some(sources)).await
}

async fn source_matches(
    job: &Download,
    provider: &Provider,
    cancel: &CancellationToken,
) -> Result<bool> {
    let link = format!("https://cloud.mail.ru/public/{}", job.remote.public_id);
    let result = tokio::select! {
        _ = cancel.cancelled() => bail!("Recovery paused"),
        result = provider.resolve(&link) => result,
    };
    match result {
        Ok(fresh) => {
            ensure!(
                fresh == job.remote,
                "Source content changed; recovery stopped"
            );
            Ok(true)
        }
        Err(error) => {
            tracing::warn!(%error, "Cannot refresh source metadata for recovery");
            Ok(false)
        }
    }
}

async fn attempt_inner(
    job: Download,
    provider: Provider,
    backup_root: PathBuf,
    cancel: CancellationToken,
    progress: Arc<AtomicU64>,
    supplied_sources: Option<Vec<String>>,
) -> Result<Outcome> {
    if job.remote.total_bytes < (2 * DUPLICATE_BYTES) as u64 {
        return Ok(Outcome::Unavailable);
    }
    files::check_workspace(&job)?;
    ensure!(
        fs::symlink_metadata(&job.save_path).is_err_and(|e| e.kind() == io::ErrorKind::NotFound),
        "The destination already exists; recovery stopped"
    );
    let file = Arc::new(
        OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(files::part(&job))?,
    );
    file.try_lock_exclusive().context("Staging file is busy")?;
    let before = Snapshot::read(&file)?;
    ensure!(
        before.size == job.remote.total_bytes,
        "Staging file size changed"
    );
    let candidates = {
        let f = file.clone();
        let c = cancel.clone();
        let p = progress.clone();
        tokio::task::spawn_blocking(move || scan(&f, job.remote.total_bytes, &c, &p)).await??
    };
    before.unchanged(&file)?;
    tracing::debug!(job_id=%job.id, normal=candidates.normal.len(), low=candidates.low.len(), "Scanned recovery candidates");
    if candidates.normal.is_empty() && candidates.low.is_empty() {
        return Ok(Outcome::Unavailable);
    }
    if !source_matches(&job, &provider, &cancel).await? {
        return Ok(Outcome::Unavailable);
    }
    let sources = match supplied_sources {
        Some(sources) => sources,
        None => match tokio::select! {
            _ = cancel.cancelled() => bail!("Recovery paused"),
            result = provider.sources(&job.remote) => result,
        } {
            Ok(sources) => sources,
            Err(error) => {
                tracing::warn!(%error, "No recovery source available");
                return Ok(Outcome::Unavailable);
            }
        },
    };
    let mut fetcher = Fetcher {
        provider: &provider,
        sources: &sources,
        file: file.clone(),
        size: before.size,
        cancel: &cancel,
        progress: &progress,
        requests: 0,
        charged: 0,
        remaining: Duration::from_secs(120),
    };
    let mut patches = match fetcher.collect(&candidates.normal, 250_000).await {
        Ok(patches) => patches,
        Err(error) => {
            tracing::warn!(%error, "Recovery requests exhausted; falling back to a fresh transfer");
            return Ok(Outcome::Unavailable);
        }
    };
    before.unchanged(&file)?;
    let mut matched = !patches.is_empty()
        && matches_checksum(
            file.clone(),
            patches.clone(),
            &job,
            &cancel,
            progress.clone(),
            300_000,
        )
        .await?;
    tracing::debug!(job_id=%job.id, patches=patches.len(), matched, "Checked ordinary recovery plan");
    if !matched && !candidates.low.is_empty() {
        let low = match fetcher.collect(&candidates.low, 500_000).await {
            Ok(patches) => patches,
            Err(error) => {
                tracing::warn!(%error, "Low-priority recovery requests exhausted");
                return Ok(Outcome::Unavailable);
            }
        };
        patches.extend(low);
        patches = merge_patches(patches)?;
        before.unchanged(&file)?;
        matched = !patches.is_empty()
            && matches_checksum(
                file.clone(),
                patches.clone(),
                &job,
                &cancel,
                progress.clone(),
                550_000,
            )
            .await?;
    }
    before.unchanged(&file)?;
    if !matched {
        return Ok(Outcome::Unavailable);
    }
    if !source_matches(&job, &provider, &cancel).await? {
        return Ok(Outcome::Unavailable);
    }
    ensure!(!cancel.is_cancelled(), "Recovery paused");
    let regions = patches.len();
    let bytes = patches.iter().map(|p| p.original.len()).sum();
    let after = {
        let f = file.clone();
        let c = cancel.clone();
        let p = progress.clone();
        let j = job.clone();
        tokio::task::spawn_blocking(move || apply(&f, &before, &j, &backup_root, &patches, &c, &p))
            .await??
    };
    // Verify actual disk contents, even after a successful virtual-file checksum.
    let matched = matches_checksum(
        file.clone(),
        Vec::new(),
        &job,
        &cancel,
        progress.clone(),
        800_000,
    )
    .await?;
    after.unchanged(&file)?;
    if !matched {
        return Ok(Outcome::Unavailable);
    }
    progress.store(PROGRESS_MAX, Ordering::Relaxed);
    Ok(Outcome::Repaired { regions, bytes })
}

struct Fetcher<'a> {
    provider: &'a Provider,
    sources: &'a [String],
    file: Arc<File>,
    size: u64,
    cancel: &'a CancellationToken,
    progress: &'a AtomicU64,
    requests: usize,
    charged: usize,
    remaining: Duration,
}
impl Fetcher<'_> {
    async fn read(&mut self, source: &str, region: Region) -> Result<Vec<u8>> {
        let len = (region.end - region.start) as usize;
        ensure!(
            len as u64 <= MAX_RANGE && self.requests < 192 && self.charged + len <= 8 * 1024 * 1024,
            "Recovery request budget exceeded"
        );
        self.requests += 1;
        self.charged += len;
        let started = Instant::now();
        let result = tokio::time::timeout(
            self.remaining,
            self.provider
                .read_range(source, region.start, len, self.size, self.cancel),
        )
        .await;
        self.remaining = self.remaining.saturating_sub(started.elapsed());
        result.context("Recovery request time budget exceeded")?
    }
    async fn collect(&mut self, regions: &[Region], base: u64) -> Result<Vec<Patch>> {
        let mut patches = Vec::new();
        for (index, &region) in regions.iter().enumerate() {
            ensure!(!self.cancel.is_cancelled(), "Recovery paused");
            ensure!(
                !self.remaining.is_zero() && self.requests < 192,
                "Recovery request budget exceeded"
            );
            for source in self.sources {
                let pair = async {
                    let first = self.read(source, region).await?;
                    let second = self.read(source, region).await?;
                    ensure!(first == second, "Recovery source responses disagree");
                    Ok::<_, anyhow::Error>(first)
                }
                .await;
                let fresh = match pair {
                    Ok(data) => data,
                    Err(error) => {
                        ensure!(!self.cancel.is_cancelled(), "Recovery paused");
                        tracing::debug!(%error, "Recovery range rejected");
                        continue;
                    }
                };
                let mut original = vec![0u8; fresh.len()];
                self.file.read_exact_at(&mut original, region.start)?;
                let Some(first) = original.iter().zip(&fresh).position(|(a, b)| a != b) else {
                    continue;
                };
                let last = original
                    .iter()
                    .zip(&fresh)
                    .rposition(|(a, b)| a != b)
                    .unwrap()
                    + 1;
                patches.push(Patch {
                    start: region.start + first as u64,
                    original: original[first..last].to_vec(),
                    replacement: fresh[first..last].to_vec(),
                });
                break;
            }
            self.progress.fetch_max(
                base + (index + 1) as u64 * 50_000 / regions.len().max(1) as u64,
                Ordering::Relaxed,
            );
        }
        merge_patches(patches)
    }
}

fn merge_patches(mut patches: Vec<Patch>) -> Result<Vec<Patch>> {
    patches.sort_by_key(|p| p.start);
    let mut result: Vec<Patch> = Vec::new();
    for patch in patches {
        if let Some(last) = result.last_mut().filter(|p| patch.start <= p.end()) {
            let offset = (patch.start - last.start) as usize;
            let overlap = last
                .original
                .len()
                .saturating_sub(offset)
                .min(patch.original.len());
            ensure!(
                last.original[offset..offset + overlap] == patch.original[..overlap]
                    && last.replacement[offset..offset + overlap] == patch.replacement[..overlap],
                "Overlapping recovery responses disagree"
            );
            last.original.extend_from_slice(&patch.original[overlap..]);
            last.replacement
                .extend_from_slice(&patch.replacement[overlap..]);
        } else {
            result.push(patch);
        }
    }
    ensure!(
        result.iter().map(|p| p.original.len()).sum::<usize>() <= 4 * 1024 * 1024,
        "Recovery patch budget exceeded"
    );
    Ok(result)
}

struct Overlay {
    file: Arc<File>,
    patches: Vec<Patch>,
    position: u64,
    size: u64,
    progress: Arc<AtomicU64>,
    base: u64,
}
impl Read for Overlay {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.file.read_at(buffer, self.position)?;
        let end = self.position + count as u64;
        for patch in &self.patches {
            let left = self.position.max(patch.start);
            let right = end.min(patch.end());
            if left < right {
                buffer[(left - self.position) as usize..(right - self.position) as usize]
                    .copy_from_slice(
                        &patch.replacement
                            [(left - patch.start) as usize..(right - patch.start) as usize],
                    );
            }
        }
        self.position = end;
        self.progress.fetch_max(
            self.base + (end.min(self.size) as u128 * 200_000 / self.size.max(1) as u128) as u64,
            Ordering::Relaxed,
        );
        Ok(count)
    }
}

async fn matches_checksum(
    file: Arc<File>,
    patches: Vec<Patch>,
    job: &Download,
    cancel: &CancellationToken,
    progress: Arc<AtomicU64>,
    base: u64,
) -> Result<bool> {
    let size = job.remote.total_bytes;
    let expected = job.remote.checksum.clone();
    let cancel = cancel.clone();
    tokio::task::spawn_blocking(move || {
        let mut reader = Overlay {
            file,
            patches,
            position: 0,
            size,
            progress,
            base,
        };
        let digest = checksum::digest_reader(&mut reader, size, &cancel, &AtomicU64::new(0))?;
        Ok(digest.eq_ignore_ascii_case(&expected))
    })
    .await?
}

fn secure_directory(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(info) => ensure!(
            info.is_dir() && !info.file_type().is_symlink(),
            "Recovery backup path is not a directory"
        ),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            fs::DirBuilder::new().mode(0o700).create(path)?;
            File::open(path.parent().context("Recovery directory has no parent")?)?.sync_all()?;
        }
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

fn write_backup(path: &Path, data: &[u8]) -> Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(data)?;
    file.sync_all()?;
    Ok(())
}

fn apply(
    file: &File,
    before: &Snapshot,
    job: &Download,
    backup_root: &Path,
    patches: &[Patch],
    cancel: &CancellationToken,
    progress: &AtomicU64,
) -> Result<Snapshot> {
    ensure!(!cancel.is_cancelled(), "Recovery paused");
    before.unchanged(file)?;
    files::check_workspace(job)?;
    ensure!(
        fs::symlink_metadata(&job.save_path).is_err_and(|e| e.kind() == io::ErrorKind::NotFound),
        "The destination already exists; recovery stopped"
    );
    let named = fs::symlink_metadata(files::part(job))?;
    ensure!(
        named.dev() == before.device && named.ino() == before.inode,
        "Staging file was replaced during recovery"
    );
    ensure!(
        !job.id.is_empty()
            && job.id.len() <= 128
            && job
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
        "Invalid recovery owner"
    );
    secure_directory(backup_root)?;
    let owner = backup_root.join(&job.id);
    secure_directory(&owner)?;
    let backup = owner.join(uuid::Uuid::new_v4().to_string());
    secure_directory(&backup)?;
    let mut records = Vec::new();
    for (index, patch) in patches.iter().enumerate() {
        let mut actual = vec![0u8; patch.original.len()];
        file.read_exact_at(&mut actual, patch.start)?;
        ensure!(actual == patch.original, "Original repair bytes changed");
        let original = format!("{index:03}.original");
        let replacement = format!("{index:03}.replacement");
        write_backup(&backup.join(&original), &patch.original)?;
        write_backup(&backup.join(&replacement), &patch.replacement)?;
        records.push(serde_json::json!({"offset":patch.start,"length":patch.original.len(),"original":original,"replacement":replacement}));
    }
    write_backup(
        &backup.join("repair.json"),
        &serde_json::to_vec_pretty(
            &serde_json::json!({"version":1,"jobId":job.id,"remote":job.remote,"device":before.device,"inode":before.inode,"patches":records}),
        )?,
    )?;
    File::open(&backup)?.sync_all()?;
    before.unchanged(file)?;
    for patch in patches {
        ensure!(!cancel.is_cancelled(), "Recovery paused");
        file.write_all_at(&patch.replacement, patch.start)?;
    }
    crate::files::sync(file)?;
    for patch in patches {
        let mut actual = vec![0u8; patch.replacement.len()];
        file.read_exact_at(&mut actual, patch.start)?;
        ensure!(
            actual == patch.replacement,
            "Recovery write verification failed"
        );
    }
    progress.fetch_max(800_000, Ordering::Relaxed);
    tracing::info!(job_id=%job.id, regions=patches.len(), "Applied checksum-validated recovery plan; original bytes backed up");
    Snapshot::read(file)
}

#[cfg(test)]
pub(crate) mod tests;
