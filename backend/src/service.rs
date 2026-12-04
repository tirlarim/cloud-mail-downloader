use crate::{
    checksum,
    engine::Engine,
    files,
    model::{Download, Status, now},
    provider::Provider,
    recovery,
    settings::{Settings, SettingsUpdate, validate_connections},
    stats::Stats,
    store::Store,
};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::{
    sync::{RwLock, mpsc, oneshot},
    task::JoinHandle,
};
use tokio_util::sync::CancellationToken;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Add {
    pub link: String,
    pub directory: String,
    pub connections: Option<u32>,
}
const MAX_CHECKSUM_RETRIES: u32 = 2;
/// aria2 restarts allowed within the window before the service stops.
const MAX_ENGINE_RESTARTS: usize = 5;
const ENGINE_RESTART_WINDOW_MS: u64 = 10 * 60 * 1000;
const ENGINE_RESTARTED: &str = "The download engine restarted. Resuming the download.";
async fn refresh_completed_file(job: &mut Download) {
    if job.status != Status::Completed {
        return;
    }
    let missing = match tokio::fs::symlink_metadata(&job.save_path).await {
        Ok(info) => !info.is_file(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => true,
        // A temporary access error does not establish that a file is missing.
        Err(_) => false,
    };
    if missing {
        job.status = Status::Missing;
    }
}
fn reset_progress(job: &mut Download) {
    job.downloaded_bytes = 0;
    job.session_bytes = 0;
    job.bytes_per_second = 0;
    job.parallel_connections = 0;
    job.active_seconds = 0.;
    job.completed_pieces = 0;
    job.downloaded_at = None;
    job.verified_at = None;
    job.verification_progress = 0.;
    job.attempts = 0;
    job.failure = None;
    job.error = None;
    job.retry_at = None;
}
pub enum Command {
    Add(Add),
    Action(String, String),
    Comment(String, String),
    Remove(String),
    UpdateSettings(SettingsUpdate),
    Shutdown,
}
pub struct Request {
    pub command: Command,
    pub reply: oneshot::Sender<Result<()>>,
}
#[derive(Clone)]
pub struct Service {
    pub jobs: Arc<RwLock<Vec<Download>>>,
    pub stats: Arc<RwLock<Stats>>,
    settings: Arc<RwLock<Settings>>,
    max_active_override: Option<usize>,
    tx: mpsc::Sender<Request>,
}
impl Service {
    pub async fn command(&self, command: Command) -> Result<()> {
        let (reply, result) = oneshot::channel();
        self.tx
            .send(Request { command, reply })
            .await
            .context("Service stopped")?;
        result.await.context("Service stopped")?
    }
    pub async fn settings(&self) -> (Settings, Option<usize>) {
        (self.settings.read().await.clone(), self.max_active_override)
    }
    pub async fn start(
        store: Store,
        engine: Engine,
        provider: Provider,
        max_active_override: Option<usize>,
    ) -> Result<(Self, JoinHandle<Result<()>>)> {
        let settings = Arc::new(RwLock::new(store.load_settings().await?));
        let mut jobs = store.load().await?;
        for job in &mut jobs {
            // Resume is explicit after a service restart, as in the native app.
            if job.status.busy() {
                job.status = Status::Paused;
            }
            job.bytes_per_second = 0;
            job.parallel_connections = 0;
            job.session_bytes = 0;
            refresh_completed_file(job).await;
            store.save(job).await?;
        }
        let jobs = Arc::new(RwLock::new(jobs));
        let stats = Arc::new(RwLock::new(Stats::new(now())));
        let (tx, rx) = mpsc::channel(32);
        let service = Self {
            jobs: jobs.clone(),
            stats: stats.clone(),
            settings: settings.clone(),
            max_active_override,
            tx,
        };
        let coordinator = Coordinator {
            jobs: jobs.read().await.clone(),
            view: jobs.clone(),
            stats,
            store,
            engine,
            provider,
            running: HashMap::new(),
            settings,
            max_active_override,
            engine_restarts: Vec::new(),
        };
        Ok((service, tokio::spawn(coordinator.run(rx))))
    }
}
enum Running {
    Resolving(JoinHandle<Result<Vec<String>>>),
    Transfer {
        gid: String,
        last: u64,
    },
    Verify {
        task: JoinHandle<Result<()>>,
        cancel: CancellationToken,
        checked: Arc<AtomicU64>,
    },
    Repair {
        task: JoinHandle<Result<recovery::Outcome>>,
        cancel: CancellationToken,
        progress: Arc<AtomicU64>,
    },
}
struct Coordinator {
    jobs: Vec<Download>,
    view: Arc<RwLock<Vec<Download>>>,
    stats: Arc<RwLock<Stats>>,
    store: Store,
    engine: Engine,
    provider: Provider,
    running: HashMap<String, Running>,
    settings: Arc<RwLock<Settings>>,
    max_active_override: Option<usize>,
    /// When aria2 was last restarted, within the restart window.
    engine_restarts: Vec<u64>,
}
impl Coordinator {
    async fn run(mut self, mut rx: mpsc::Receiver<Request>) -> Result<()> {
        let mut timer = tokio::time::interval(Duration::from_millis(500));
        timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut last_save = now();
        loop {
            tokio::select! {
                request=rx.recv() => {
                    let Some(request)=request else { break; };
                    if matches!(request.command,Command::Shutdown) { let _=request.reply.send(Ok(())); break; }
                    let result=self.handle(request.command).await;
                    self.stats.write().await.update_activity(&self.jobs);
                    *self.view.write().await=self.jobs.clone();
                    let _=request.reply.send(result);
                }
                _=timer.tick() => {
                    if now()-last_save >= 2000 {
                        for job in &mut self.jobs { refresh_completed_file(job).await; }
                    }
                    self.tick().await?;
                    self.stats.write().await.record(now(),&self.jobs);
                    *self.view.write().await=self.jobs.clone();
                    if now()-last_save >= 2000 {
                        for job in &self.jobs { self.store.save(job).await?; }
                        last_save=now();
                    }
                }
            }
        }
        for id in self.running.keys().cloned().collect::<Vec<_>>() {
            self.stop(&id).await?;
        }
        self.engine.shutdown().await;
        for job in &mut self.jobs {
            if job.status.busy() {
                job.status = Status::Paused;
            }
            job.bytes_per_second = 0;
            job.parallel_connections = 0;
            self.store.save(job).await?;
        }
        *self.view.write().await = self.jobs;
        Ok(())
    }
    fn index(&self, id: &str) -> Result<usize> {
        self.jobs
            .iter()
            .position(|j| j.id == id)
            .context("Download not found")
    }
    async fn stop(&mut self, id: &str) -> Result<()> {
        if let Some(running) = self.running.remove(id) {
            match running {
                Running::Resolving(task) => {
                    task.abort();
                    let _ = task.await;
                }
                Running::Transfer { gid, last } => {
                    if let Err(error) = self.release(&gid).await {
                        self.running
                            .insert(id.into(), Running::Transfer { gid, last });
                        return Err(error);
                    }
                }
                Running::Verify { task, cancel, .. } => {
                    cancel.cancel();
                    let _ = task.await;
                }
                Running::Repair { task, cancel, .. } => {
                    cancel.cancel();
                    // Never detach a worker that may still be writing patches.
                    let _ = task.await;
                }
            }
        }
        Ok(())
    }
    /// Removes a download from aria2. If aria2 cannot confirm that, it is
    /// restarted, which also stops the writer.
    async fn release(&mut self, gid: &str) -> Result<()> {
        if let Err(error) = self.engine.discard(gid).await {
            self.restart_engine(error.context("aria2 did not release a download"))
                .await?;
        }
        Ok(())
    }
    /// Replaces a crashed or unresponsive aria2 and schedules its transfers to
    /// resume from their partial data. Stops the service if aria2 keeps failing.
    async fn restart_engine(&mut self, error: anyhow::Error) -> Result<()> {
        let at = now();
        self.engine_restarts
            .retain(|time| at.saturating_sub(*time) < ENGINE_RESTART_WINDOW_MS);
        if self.engine_restarts.len() >= MAX_ENGINE_RESTARTS {
            return Err(error.context("aria2 failed repeatedly; stopping downloads"));
        }
        self.engine_restarts.push(at);
        tracing::warn!(error = format!("{error:#}"), "Restarting aria2");
        self.engine
            .restart()
            .await
            .context("Cannot restart aria2")?;
        let transfers: Vec<String> = self
            .running
            .iter()
            .filter(|(_, running)| matches!(running, Running::Transfer { .. }))
            .map(|(id, _)| id.clone())
            .collect();
        for id in transfers {
            self.running.remove(&id);
            let i = self.index(&id)?;
            self.resume_after_restart(i).await?;
        }
        Ok(())
    }
    async fn resume_after_restart(&mut self, i: usize) -> Result<()> {
        let delay = 2000 * self.engine_restarts.len() as u64;
        let job = &mut self.jobs[i];
        job.status = Status::RetryWaiting;
        job.error = Some(ENGINE_RESTARTED.into());
        job.retry_at = Some(now() + delay);
        job.bytes_per_second = 0;
        job.parallel_connections = 0;
        self.store.save(job).await
    }
    async fn handle(&mut self, command: Command) -> Result<()> {
        match command {
            Command::Add(add) => {
                let connections = add
                    .connections
                    .unwrap_or(self.settings.read().await.connections_per_file);
                validate_connections(connections)?;
                let remote = self.provider.resolve(&add.link).await?;
                let (directory, _) = files::validate_destination(&add.directory, &remote)?;
                let path = directory.join(&remote.name).to_string_lossy().into_owned();
                ensure!(
                    !self.jobs.iter().any(|j| j.save_path == path),
                    "This destination is already in the queue"
                );
                let job = Download {
                    id: uuid::Uuid::new_v4().to_string(),
                    remote,
                    status: Status::Queued,
                    downloaded_bytes: 0,
                    session_bytes: 0,
                    bytes_per_second: 0,
                    active_seconds: 0.,
                    piece_bytes: 1024 * 1024,
                    completed_pieces: 0,
                    parallel_connections: 0,
                    max_connections: connections,
                    added_at: now(),
                    downloaded_at: None,
                    verified_at: None,
                    verification_progress: 0.,
                    failure: None,
                    error: None,
                    save_path: path,
                    save_directory: directory.to_string_lossy().into_owned(),
                    comment: String::new(),
                    attempts: 0,
                    retry_at: None,
                    checksum_retries: 0,
                    restart_required: false,
                };
                files::create_workspace(&job)?;
                self.store.save(&job).await?;
                self.jobs.push(job);
            }
            Command::Action(id, action) => {
                let i = self.index(&id)?;
                match action.as_str() {
                    "pause" => {
                        ensure!(
                            self.jobs[i].status.busy() || self.jobs[i].status == Status::Queued,
                            "This download cannot be paused"
                        );
                        self.stop(&id).await?;
                        self.jobs[i].status = Status::Paused;
                        self.jobs[i].bytes_per_second = 0;
                        self.jobs[i].parallel_connections = 0;
                    }
                    "resume" | "retry" => {
                        ensure!(
                            matches!(self.jobs[i].status, Status::Paused | Status::Failed),
                            "This download cannot be resumed"
                        );
                        if action == "retry" {
                            if self.jobs[i].failure.as_deref() == Some("checksum") {
                                // An explicit retry also gives retained legacy
                                // data a chance to be repaired before resetting.
                                self.jobs[i].restart_required = false;
                            }
                            self.jobs[i].checksum_retries = 0;
                        }
                        self.jobs[i].status = Status::Queued;
                        self.jobs[i].failure = None;
                        self.jobs[i].error = None;
                        self.jobs[i].attempts = 0;
                        self.jobs[i].retry_at = None;
                    }
                    "redownload" => {
                        ensure!(
                            self.jobs[i].status == Status::Missing,
                            "Only missing downloads can be downloaded again"
                        );
                        files::prepare_redownload(&self.jobs[i])?;
                        let mut job = self.jobs[i].clone();
                        reset_progress(&mut job);
                        job.status = Status::Queued;
                        job.checksum_retries = 0;
                        job.restart_required = true;
                        self.store.save(&job).await?;
                        self.jobs[i] = job;
                        return Ok(());
                    }
                    _ => bail!("Unknown download action"),
                }
                self.store.save(&self.jobs[i]).await?;
            }
            Command::Comment(id, comment) => {
                ensure!(comment.len() <= 16 * 1024, "Comment is too long");
                let i = self.index(&id)?;
                self.jobs[i].comment = comment;
                self.store.save(&self.jobs[i]).await?;
            }
            Command::Remove(id) => {
                let i = self.index(&id)?;
                self.stop(&id).await?;
                self.store.delete(&id).await?;
                self.jobs.remove(i);
            }
            Command::UpdateSettings(update) => {
                let mut settings = self.settings.read().await.clone();
                settings.apply(update, self.max_active_override.is_some())?;
                self.store.save_settings(&settings).await?;
                *self.settings.write().await = settings;
            }
            Command::Shutdown => {}
        }
        Ok(())
    }
    async fn fail(&mut self, i: usize, kind: &str, error: String) -> Result<()> {
        self.jobs[i].status = Status::Failed;
        self.jobs[i].failure = Some(kind.into());
        self.jobs[i].error = Some(error);
        self.jobs[i].bytes_per_second = 0;
        self.jobs[i].parallel_connections = 0;
        self.store.save(&self.jobs[i]).await
    }
    async fn retry(&mut self, i: usize, error: String) -> Result<()> {
        let job = &mut self.jobs[i];
        job.attempts += 1;
        job.bytes_per_second = 0;
        job.parallel_connections = 0;
        if job.attempts >= 8 {
            return self.fail(i, "network", error).await;
        }
        job.status = Status::RetryWaiting;
        job.error = Some(error);
        job.retry_at = Some(now() + 1000 * (1u64 << job.attempts.min(6)));
        self.store.save(job).await
    }
    async fn retry_checksum(&mut self, i: usize) -> Result<()> {
        let job = &mut self.jobs[i];
        job.restart_required = true;
        job.failure = Some("checksum".into());
        job.bytes_per_second = 0;
        job.parallel_connections = 0;
        job.retry_at = None;
        if job.checksum_retries >= MAX_CHECKSUM_RETRIES {
            return self
                .fail(
                    i,
                    "checksum",
                    "Checksum mismatch after 3 attempts. Retry to download again.".into(),
                )
                .await;
        }
        job.checksum_retries += 1;
        job.status = Status::RetryWaiting;
        job.error = Some(format!(
            "Checksum mismatch. Retrying download ({}/{}).",
            job.checksum_retries, MAX_CHECKSUM_RETRIES
        ));
        job.retry_at = Some(now() + 10_000);
        self.store.save(job).await
    }
    async fn prepare_restart(&mut self, i: usize) -> Result<()> {
        let job = &mut self.jobs[i];
        if !job.restart_required {
            return Ok(());
        }
        files::reset_corrupt_transfer(job)?;
        reset_progress(job);
        job.restart_required = false;
        self.store.save(job).await
    }
    fn verify(&mut self, i: usize) {
        let job = &mut self.jobs[i];
        job.status = Status::Verifying;
        job.bytes_per_second = 0;
        job.parallel_connections = 0;
        job.verification_progress = 0.;
        job.downloaded_at.get_or_insert(now());
        let cancel = CancellationToken::new();
        let checked = Arc::new(AtomicU64::new(0));
        let path = files::part(job);
        let size = job.remote.total_bytes;
        let expected = job.remote.checksum.clone();
        let c = cancel.clone();
        let p = checked.clone();
        let task =
            tokio::task::spawn_blocking(move || checksum::verify(&path, size, &expected, &c, &p));
        self.running.insert(
            job.id.clone(),
            Running::Verify {
                task,
                cancel,
                checked,
            },
        );
    }
    async fn repair(&mut self, i: usize) -> Result<()> {
        let job = &mut self.jobs[i];
        job.status = Status::Repairing;
        job.failure = Some("checksum".into());
        job.error = Some("Checksum mismatch. Attempting automatic repair.".into());
        job.verification_progress = 0.;
        self.store.save(job).await?;
        let cancel = CancellationToken::new();
        let progress = Arc::new(AtomicU64::new(0));
        let task = tokio::spawn(recovery::attempt(
            job.clone(),
            self.provider.clone(),
            self.store.recovery_directory().to_owned(),
            cancel.clone(),
            progress.clone(),
        ));
        self.running.insert(
            job.id.clone(),
            Running::Repair {
                task,
                cancel,
                progress,
            },
        );
        Ok(())
    }
    async fn verified(&mut self, i: usize) -> Result<()> {
        if let Err(error) = files::finalize(&self.jobs[i]) {
            return self.fail(i, "storage", error.to_string()).await;
        }
        let job = &mut self.jobs[i];
        job.status = Status::Completed;
        job.verified_at = Some(now());
        job.verification_progress = 1.;
        job.downloaded_bytes = job.remote.total_bytes;
        job.failure = None;
        job.error = None;
        job.retry_at = None;
        job.restart_required = false;
        self.store.save(job).await?;
        // Completed state is durable before owned staging is removed.
        if let Err(error) = files::cleanup_staging(job) {
            tracing::warn!(%error, "Verified file saved; staging cleanup failed");
        }
        Ok(())
    }
    async fn tick(&mut self) -> Result<()> {
        for i in 0..self.jobs.len() {
            let id = self.jobs[i].id.clone();
            let Some(running) = self.running.remove(&id) else {
                continue;
            };
            match running {
                Running::Resolving(task) => {
                    if !task.is_finished() {
                        self.running.insert(id, Running::Resolving(task));
                        continue;
                    }
                    // A restart can interrupt a rename-based publication after the
                    // verified data moved. Complete it without the source.
                    if matches!(files::published_by_rename(&self.jobs[i]), Ok(true)) {
                        self.verified(i).await?;
                        continue;
                    }
                    match task.await? {
                        Ok(sources) => {
                            if let Err(e) = files::check_workspace(&self.jobs[i]) {
                                self.fail(i, "storage", e.to_string()).await?;
                                continue;
                            }
                            if let Err(e) = self.prepare_restart(i).await {
                                self.fail(i, "storage", e.to_string()).await?;
                                continue;
                            }
                            // A complete transfer may have lost its final state during a crash.
                            if self.jobs[i].remote.total_bytes == 0
                                && !files::regular(&files::part(&self.jobs[i]))?
                            {
                                std::fs::File::create_new(files::part(&self.jobs[i]))?;
                            }
                            let map = files::workspace(&self.jobs[i]).join("download.part.aria2");
                            if files::regular(&files::part(&self.jobs[i]))?
                                && (self.jobs[i].downloaded_bytes
                                    == self.jobs[i].remote.total_bytes
                                    || (!files::regular(&map)?
                                        && std::fs::metadata(files::part(&self.jobs[i]))?.len()
                                            == self.jobs[i].remote.total_bytes))
                            {
                                self.verify(i);
                                continue;
                            }
                            if let Err(e) = files::ensure_resumable(&self.jobs[i]) {
                                self.fail(i, "storage", e.to_string()).await?;
                                continue;
                            }
                            match self
                                .engine
                                .add(&self.jobs[i], &files::workspace(&self.jobs[i]), &sources)
                                .await
                            {
                                Ok(gid) => {
                                    self.jobs[i].status = Status::Downloading;
                                    self.jobs[i].error = None;
                                    self.running.insert(id, Running::Transfer { gid, last: 0 });
                                }
                                // An uncertain add could have created a writer. Restarting
                                // aria2 stops it before the download is added again.
                                Err(e) => {
                                    self.restart_engine(
                                        e.context("aria2 did not confirm a new download"),
                                    )
                                    .await?;
                                    self.resume_after_restart(i).await?;
                                }
                            }
                        }
                        Err(e) => {
                            if e.to_string().starts_with("Source content changed") {
                                self.fail(i, "source_changed", e.to_string()).await?;
                            } else {
                                self.retry(i, e.to_string()).await?;
                            }
                        }
                    }
                }
                Running::Transfer { gid, mut last } => {
                    let snapshot = match self.engine.snapshot(&gid).await {
                        Ok(s) => s,
                        Err(e) => {
                            self.restart_engine(e.context("aria2 is unresponsive"))
                                .await?;
                            self.resume_after_restart(i).await?;
                            continue;
                        }
                    };
                    let length = snapshot["completedLength"]
                        .as_str()
                        .unwrap_or("0")
                        .parse::<u64>()?;
                    let job = &mut self.jobs[i];
                    if last > 0 {
                        job.session_bytes += length.saturating_sub(last);
                    } else {
                        job.session_bytes += length.saturating_sub(job.downloaded_bytes);
                    }
                    last = length;
                    job.downloaded_bytes = length;
                    job.bytes_per_second =
                        snapshot["downloadSpeed"].as_str().unwrap_or("0").parse()?;
                    job.parallel_connections =
                        snapshot["connections"].as_str().unwrap_or("0").parse()?;
                    job.piece_bytes = snapshot["pieceLength"]
                        .as_str()
                        .unwrap_or("1048576")
                        .parse()?;
                    job.completed_pieces = snapshot["bitfield"]
                        .as_str()
                        .unwrap_or("")
                        .chars()
                        .filter_map(|c| c.to_digit(16))
                        .map(|v| v.count_ones() as u64)
                        .sum();
                    job.active_seconds += 0.5;
                    match snapshot["status"].as_str() {
                        Some("complete") => {
                            self.release(&gid).await?;
                            self.store.save(&self.jobs[i]).await?;
                            self.verify(i);
                        }
                        Some("error" | "removed") => {
                            self.release(&gid).await?;
                            let code = snapshot["errorCode"].as_str().unwrap_or("0");
                            let error = format!(
                                "aria2 {code}: {}",
                                snapshot["errorMessage"]
                                    .as_str()
                                    .unwrap_or("Transfer failed")
                            );
                            if matches!(code, "9" | "13" | "14" | "15" | "16" | "18") {
                                self.fail(i, "storage", error).await?;
                            } else {
                                self.retry(i, error).await?;
                            }
                        }
                        _ => {
                            self.running.insert(id, Running::Transfer { gid, last });
                        }
                    }
                }
                Running::Verify {
                    task,
                    cancel,
                    checked,
                } => {
                    self.jobs[i].verification_progress = if self.jobs[i].remote.total_bytes == 0 {
                        1.
                    } else {
                        checked.load(Ordering::Relaxed) as f64
                            / self.jobs[i].remote.total_bytes as f64
                    };
                    if !task.is_finished() {
                        self.running.insert(
                            id,
                            Running::Verify {
                                task,
                                cancel,
                                checked,
                            },
                        );
                        continue;
                    }
                    match task.await? {
                        Ok(()) => self.verified(i).await?,
                        Err(e) => {
                            if e.to_string().contains("Checksum mismatch") {
                                self.repair(i).await?;
                            } else {
                                self.fail(i, "storage", e.to_string()).await?;
                            }
                        }
                    }
                }
                Running::Repair {
                    task,
                    cancel,
                    progress,
                } => {
                    self.jobs[i].verification_progress =
                        progress.load(Ordering::Relaxed) as f64 / recovery::PROGRESS_MAX as f64;
                    if !task.is_finished() {
                        self.running.insert(
                            id,
                            Running::Repair {
                                task,
                                cancel,
                                progress,
                            },
                        );
                        continue;
                    }
                    match task.await? {
                        Ok(recovery::Outcome::Repaired { regions, bytes }) => {
                            tracing::info!(job_id=%id, regions, bytes, "Recovered download; full checksum matched");
                            self.verified(i).await?;
                        }
                        Ok(recovery::Outcome::Unavailable) => self.retry_checksum(i).await?,
                        Err(error) => {
                            let kind = if error.to_string().starts_with("Source content changed") {
                                "source_changed"
                            } else {
                                "storage"
                            };
                            self.fail(i, kind, error.to_string()).await?;
                        }
                    }
                }
            }
        }
        let max_active = self
            .max_active_override
            .or(self.settings.read().await.max_active);
        for i in 0..self.jobs.len() {
            if max_active.is_some_and(|limit| self.running.len() >= limit) {
                break;
            }
            let job = &mut self.jobs[i];
            if job.status != Status::Queued
                && !(job.status == Status::RetryWaiting && job.retry_at.is_some_and(|t| t <= now()))
            {
                continue;
            }
            job.status = Status::Resolving;
            self.store.save(job).await?;
            let remote = job.remote.clone();
            let provider = self.provider.clone();
            let task = tokio::spawn(async move {
                let fresh = provider
                    .resolve(&format!(
                        "https://cloud.mail.ru/public/{}",
                        remote.public_id
                    ))
                    .await?;
                ensure!(
                    fresh == remote,
                    "Source content changed; partial data has been preserved. Start a new download in another folder"
                );
                provider.sources(&fresh).await
            });
            self.running
                .insert(job.id.clone(), Running::Resolving(task));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, body::Body, http::Response, routing::get};
    use std::path::PathBuf;

    #[tokio::test]
    async fn new_settings_apply_to_new_jobs_and_available_slots() -> Result<()> {
        let fixture = recovery::tests::Fixture::start(Vec::new(), &[]).await?;
        let store = Store::open(&fixture.root.path().join("jobs.sqlite")).await?;
        let engine = Engine::launch(&PathBuf::from(
            std::env::var("CLOUDMAIL_ARIA2").unwrap_or_else(|_| "aria2c".into()),
        ))
        .await?;
        let mut coordinator = Coordinator {
            jobs: Vec::new(),
            view: Default::default(),
            stats: Arc::new(RwLock::new(Stats::new(now()))),
            store,
            engine,
            provider: fixture.provider.clone(),
            running: HashMap::new(),
            settings: Default::default(),
            max_active_override: None,
            engine_restarts: Vec::new(),
        };
        for (index, connections) in [None, None, Some(7)]
            .into_iter()
            .chain(std::iter::repeat_n(None, 14))
            .enumerate()
        {
            if index == 1 {
                coordinator
                    .handle(Command::UpdateSettings(serde_json::from_value(
                        serde_json::json!({"connectionsPerFile":4}),
                    )?))
                    .await?;
            }
            let destination = fixture.root.path().join(index.to_string());
            std::fs::create_dir(&destination)?;
            coordinator
                .handle(Command::Add(Add {
                    link: "https://cloud.mail.ru/public/a/b".into(),
                    directory: destination.to_str().unwrap().into(),
                    connections,
                }))
                .await?;
        }
        assert_eq!(
            coordinator.jobs[..3]
                .iter()
                .map(|job| job.max_connections)
                .collect::<Vec<_>>(),
            [8, 4, 7]
        );

        // Keep two active jobs stable while the scheduler processes the changes.
        for job in &mut coordinator.jobs[..2] {
            job.status = Status::Resolving;
            coordinator.running.insert(
                job.id.clone(),
                Running::Resolving(tokio::spawn(std::future::pending())),
            );
        }
        coordinator
            .handle(Command::UpdateSettings(serde_json::from_value(
                serde_json::json!({"maxActive":1}),
            )?))
            .await?;
        coordinator.tick().await?;
        assert_eq!(coordinator.running.len(), 2);
        assert_eq!(coordinator.jobs[2].status, Status::Queued);

        coordinator
            .handle(Command::UpdateSettings(serde_json::from_value(
                serde_json::json!({"maxActive":null}),
            )?))
            .await?;
        coordinator.tick().await?;
        assert_eq!(coordinator.running.len(), 17);
        assert!(
            coordinator
                .jobs
                .iter()
                .all(|job| job.status == Status::Resolving)
        );
        for id in coordinator.running.keys().cloned().collect::<Vec<_>>() {
            coordinator.stop(&id).await?;
        }
        coordinator.engine.shutdown().await;
        Ok(())
    }

    #[tokio::test]
    async fn completed_files_are_checked_at_startup_and_while_running() -> Result<()> {
        // Empty completed files must also be tracked without treating their size as absence.
        let fixture = recovery::tests::Fixture::start(Vec::new(), &[]).await?;
        let mut job = fixture.job.clone();
        job.status = Status::Completed;
        job.verified_at = Some(now());
        job.failure = None;
        files::finalize(&job)?;
        files::cleanup_staging(&job)?;
        let store = Store::open(&fixture.root.path().join("jobs.sqlite")).await?;
        store.save(&job).await?;
        let engine = Engine::launch(&PathBuf::from(
            std::env::var("CLOUDMAIL_ARIA2").unwrap_or_else(|_| "aria2c".into()),
        ))
        .await?;
        let (service, worker) =
            Service::start(store.clone(), engine, fixture.provider.clone(), Some(0)).await?;
        assert_eq!(service.jobs.read().await[0].status, Status::Completed);
        let moved = fixture.root.path().join("moved.bin");
        std::fs::rename(&job.save_path, &moved)?;
        tokio::time::timeout(Duration::from_secs(5), async {
            while store.load().await?[0].status != Status::Missing {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            Ok::<_, anyhow::Error>(())
        })
        .await??;
        assert_eq!(service.jobs.read().await[0].status, Status::Missing);
        assert_eq!(service.jobs.read().await[0].verified_at, job.verified_at);
        assert!(moved.is_file());
        service.command(Command::Shutdown).await?;
        worker.await??;

        // An older queue may still say Completed when the file was deleted offline.
        store.save(&job).await?;
        let engine = Engine::launch(&PathBuf::from(
            std::env::var("CLOUDMAIL_ARIA2").unwrap_or_else(|_| "aria2c".into()),
        ))
        .await?;
        let (service, worker) =
            Service::start(store.clone(), engine, fixture.provider.clone(), Some(0)).await?;
        assert_eq!(service.jobs.read().await[0].status, Status::Missing);
        assert_eq!(store.load().await?[0].status, Status::Missing);
        assert_eq!(
            serde_json::to_value(&service.jobs.read().await[0])?["status"],
            "missing"
        );
        service.command(Command::Shutdown).await?;
        worker.await??;
        Ok(())
    }

    #[tokio::test]
    async fn missing_downloads_restart_safely_and_publish_a_verified_fresh_copy() -> Result<()> {
        let original = recovery::tests::random_data(64 * 1024 + 123);
        let fixture = recovery::tests::Fixture::start(original.clone(), &original).await?;
        let store = Store::open(&fixture.root.path().join("jobs.sqlite")).await?;
        let engine = Engine::launch(&PathBuf::from(
            std::env::var("CLOUDMAIL_ARIA2").unwrap_or_else(|_| "aria2c".into()),
        ))
        .await?;
        let mut coordinator = Coordinator {
            jobs: vec![fixture.job.clone()],
            view: Arc::new(RwLock::new(Vec::new())),
            stats: Arc::new(RwLock::new(Stats::new(now()))),
            store: store.clone(),
            engine,
            provider: fixture.provider.clone(),
            running: HashMap::new(),
            settings: Default::default(),
            max_active_override: Some(0),
            engine_restarts: Vec::new(),
        };
        coordinator.verified(0).await?;
        let redownload = || Command::Action(fixture.job.id.clone(), "redownload".into());
        assert!(coordinator.handle(redownload()).await.is_err());
        std::fs::remove_file(&fixture.job.save_path)?;
        refresh_completed_file(&mut coordinator.jobs[0]).await;
        assert_eq!(coordinator.jobs[0].status, Status::Missing);
        assert!(!coordinator.jobs[0].status.busy());
        assert!(
            coordinator
                .handle(Command::Action(fixture.job.id.clone(), "resume".into()))
                .await
                .is_err()
        );

        // A file that reappeared after detection must never be overwritten.
        std::fs::write(&fixture.job.save_path, b"keep this file")?;
        assert!(coordinator.handle(redownload()).await.is_err());
        assert_eq!(std::fs::read(&fixture.job.save_path)?, b"keep this file");
        std::fs::remove_file(&fixture.job.save_path)?;
        let moved = fixture.root.path().join("moved.bin");
        std::fs::write(&moved, b"keep the target")?;
        std::os::unix::fs::symlink(&moved, &fixture.job.save_path)?;
        assert!(coordinator.handle(redownload()).await.is_err());
        assert_eq!(std::fs::read(&moved)?, b"keep the target");
        std::fs::remove_file(&fixture.job.save_path)?;

        coordinator.handle(redownload()).await?;
        let queued = store.load().await?.remove(0);
        assert_eq!(queued.status, Status::Queued);
        assert_eq!(queued.id, fixture.job.id);
        assert_eq!(queued.comment, fixture.job.comment);
        assert_eq!(queued.added_at, fixture.job.added_at);
        assert_eq!(queued.downloaded_bytes, 0);
        assert_eq!(queued.completed_pieces, 0);
        assert_eq!(queued.session_bytes, 0);
        assert_eq!(queued.active_seconds, 0.);
        assert_eq!(queued.downloaded_at, None);
        assert_eq!(queued.verified_at, None);
        assert_eq!(queued.verification_progress, 0.);
        assert!(queued.restart_required);
        assert!(queued.failure.is_none());

        // Prepared sources keep the real aria2 transfer entirely on loopback.
        let sources = fixture.sources.clone();
        coordinator.running.insert(
            queued.id.clone(),
            Running::Resolving(tokio::spawn(async move { Ok(sources) })),
        );
        tokio::time::timeout(Duration::from_secs(10), async {
            while coordinator.jobs[0].status != Status::Completed {
                coordinator.tick().await?;
                ensure!(
                    coordinator.jobs[0].status != Status::Failed,
                    "{:?}",
                    coordinator.jobs[0].error
                );
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            Ok::<_, anyhow::Error>(())
        })
        .await??;
        assert_eq!(std::fs::read(&fixture.job.save_path)?, original);
        assert!(coordinator.jobs[0].verified_at.is_some());
        assert!(!files::workspace(&fixture.job).exists());

        // Leftover owned staging can be reset; another job's data is preserved.
        std::fs::remove_file(&fixture.job.save_path)?;
        refresh_completed_file(&mut coordinator.jobs[0]).await;
        let mut other = fixture.job.clone();
        other.id = "another-job".into();
        files::create_workspace(&other)?;
        std::fs::write(files::part(&other), b"keep unrelated staging")?;
        assert!(coordinator.handle(redownload()).await.is_err());
        assert_eq!(coordinator.jobs[0].status, Status::Missing);
        assert_eq!(
            std::fs::read(files::part(&other))?,
            b"keep unrelated staging"
        );
        std::fs::remove_dir_all(files::workspace(&other))?;
        files::create_workspace(&fixture.job)?;
        std::fs::write(files::part(&fixture.job), b"stale owned data")?;
        coordinator.handle(redownload()).await?;
        assert!(store.load().await?[0].restart_required);
        coordinator.prepare_restart(0).await?;
        assert!(!files::part(&fixture.job).exists());
        assert!(!store.load().await?[0].restart_required);
        coordinator.engine.shutdown().await;
        Ok(())
    }

    #[tokio::test]
    async fn file_checks_ignore_unfinished_downloads_and_reject_nonregular_destinations()
    -> Result<()> {
        let fixture = recovery::tests::Fixture::start(Vec::new(), &[]).await?;
        let mut job = fixture.job.clone();
        for status in [
            Status::Paused,
            Status::Queued,
            Status::Failed,
            Status::Downloading,
        ] {
            job.status = status;
            refresh_completed_file(&mut job).await;
            assert_eq!(job.status, status);
        }
        std::fs::create_dir(&job.save_path)?;
        job.status = Status::Completed;
        refresh_completed_file(&mut job).await;
        assert_eq!(job.status, Status::Missing);
        assert!(files::prepare_redownload(&job).is_err());
        std::fs::remove_dir(&job.save_path)?;
        std::os::unix::fs::symlink(fixture.root.path().join("absent.bin"), &job.save_path)?;
        job.status = Status::Completed;
        refresh_completed_file(&mut job).await;
        assert_eq!(job.status, Status::Missing);
        assert!(files::prepare_redownload(&job).is_err());
        Ok(())
    }

    #[tokio::test]
    async fn repaired_download_is_published_and_interrupted_recovery_is_paused() -> Result<()> {
        let original = recovery::tests::random_data(3 * 1024 * 1024);
        let mut damaged = original.clone();
        let offset = 1024 * 1024 - 17;
        damaged.copy_within(offset - recovery::DUPLICATE_BYTES..offset, offset);
        let fixture = recovery::tests::Fixture::start(original.clone(), &damaged).await?;
        let store = Store::open(&fixture.root.path().join("jobs.sqlite")).await?;
        store.save(&fixture.job).await?;
        let engine = Engine::launch(&PathBuf::from(
            std::env::var("CLOUDMAIL_ARIA2").unwrap_or_else(|_| "aria2c".into()),
        ))
        .await?;
        let (service, worker) =
            Service::start(store.clone(), engine, fixture.provider.clone(), Some(0)).await?;
        assert_eq!(service.jobs.read().await[0].status, Status::Paused);
        assert_eq!(std::fs::read(files::part(&fixture.job))?, damaged);
        service.command(Command::Shutdown).await?;
        worker.await??;

        let engine = Engine::launch(&PathBuf::from(
            std::env::var("CLOUDMAIL_ARIA2").unwrap_or_else(|_| "aria2c".into()),
        ))
        .await?;
        let mut coordinator = Coordinator {
            jobs: vec![fixture.job.clone()],
            view: Arc::new(RwLock::new(Vec::new())),
            stats: Arc::new(RwLock::new(Stats::new(now()))),
            store: store.clone(),
            engine,
            provider: fixture.provider.clone(),
            running: HashMap::new(),
            settings: Default::default(),
            max_active_override: Some(0),
            engine_restarts: Vec::new(),
        };
        let cancel = CancellationToken::new();
        let progress = Arc::new(AtomicU64::new(0));
        let task = tokio::spawn(recovery::attempt_with_sources(
            fixture.job.clone(),
            fixture.provider.clone(),
            store.recovery_directory().to_owned(),
            cancel.clone(),
            progress.clone(),
            fixture.sources.clone(),
        ));
        coordinator.running.insert(
            fixture.job.id.clone(),
            Running::Repair {
                task,
                cancel,
                progress,
            },
        );
        tokio::time::timeout(Duration::from_secs(5), async {
            while coordinator.jobs[0].status != Status::Completed {
                coordinator.tick().await?;
                ensure!(
                    coordinator.jobs[0].status != Status::Failed,
                    "{:?}",
                    coordinator.jobs[0].error
                );
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            Ok::<_, anyhow::Error>(())
        })
        .await??;
        assert_eq!(std::fs::read(&fixture.job.save_path)?, original);
        assert!(!files::workspace(&fixture.job).exists());
        let saved = store.load().await?.remove(0);
        assert!(saved.verified_at.is_some());
        assert!(saved.failure.is_none());
        assert!(!saved.restart_required);
        assert_eq!(saved.checksum_retries, 0);
        assert!(store.recovery_directory().join(&saved.id).exists());
        coordinator.engine.shutdown().await;
        Ok(())
    }

    #[tokio::test]
    async fn unrepairable_checksum_failure_falls_back_to_a_real_fresh_transfer() -> Result<()> {
        let original = recovery::tests::random_data(2 * 1024 * 1024 + 123);
        let mut damaged = original.clone();
        damaged[12345] ^= 0x55;
        let fixture = recovery::tests::Fixture::start(original.clone(), &damaged).await?;
        let store = Store::open(&fixture.root.path().join("jobs.sqlite")).await?;
        let engine = Engine::launch(&PathBuf::from(
            std::env::var("CLOUDMAIL_ARIA2").unwrap_or_else(|_| "aria2c".into()),
        ))
        .await?;
        let mut coordinator = Coordinator {
            jobs: vec![fixture.job.clone()],
            view: Arc::new(RwLock::new(Vec::new())),
            stats: Arc::new(RwLock::new(Stats::new(now()))),
            store: store.clone(),
            engine,
            provider: fixture.provider.clone(),
            running: HashMap::new(),
            settings: Default::default(),
            max_active_override: Some(0),
            engine_restarts: Vec::new(),
        };
        coordinator.verify(0);
        tokio::time::timeout(Duration::from_secs(5), async {
            while coordinator.jobs[0].status != Status::RetryWaiting {
                coordinator.tick().await?;
                ensure!(
                    coordinator.jobs[0].status != Status::Failed,
                    "{:?}",
                    coordinator.jobs[0].error
                );
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            Ok::<_, anyhow::Error>(())
        })
        .await??;
        assert!(coordinator.jobs[0].restart_required);
        assert_eq!(coordinator.jobs[0].checksum_retries, 1);
        assert_eq!(std::fs::read(files::part(&fixture.job))?, damaged);
        let sources = fixture.sources.clone();
        coordinator.running.insert(
            fixture.job.id.clone(),
            Running::Resolving(tokio::spawn(async move { Ok(sources) })),
        );
        tokio::time::timeout(Duration::from_secs(10), async {
            while coordinator.jobs[0].status != Status::Completed {
                coordinator.tick().await?;
                ensure!(
                    coordinator.jobs[0].status != Status::Failed,
                    "{:?}",
                    coordinator.jobs[0].error
                );
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            Ok::<_, anyhow::Error>(())
        })
        .await??;
        assert_eq!(std::fs::read(&fixture.job.save_path)?, original);
        assert_eq!(coordinator.jobs[0].checksum_retries, 1);
        assert!(!coordinator.jobs[0].restart_required);
        assert!(coordinator.jobs[0].failure.is_none());
        coordinator.engine.shutdown().await;
        Ok(())
    }

    fn coordinator(job: Download, store: Store, engine: Engine, provider: Provider) -> Coordinator {
        Coordinator {
            view: Arc::new(RwLock::new(vec![job.clone()])),
            stats: Arc::new(RwLock::new(Stats::new(now()))),
            jobs: vec![job],
            store,
            engine,
            provider,
            running: HashMap::new(),
            settings: Default::default(),
            max_active_override: Some(0),
            engine_restarts: Vec::new(),
        }
    }

    /// The slow loopback Range server used by the engine lifecycle tests.
    struct RangeServer {
        child: std::process::Child,
        url: String,
        hash: String,
        size: u64,
    }
    impl RangeServer {
        fn start(size: u64, delay: f64) -> Result<Self> {
            use std::io::BufRead;
            let mut child = std::process::Command::new("python3")
                .args(["tests/range_fixture.py", "--size", &size.to_string()])
                .args(["--delay", &delay.to_string()])
                .stdout(std::process::Stdio::piped())
                .spawn()?;
            let mut line = String::new();
            std::io::BufReader::new(child.stdout.take().context("fixture stdout")?)
                .read_line(&mut line)?;
            let value: serde_json::Value = serde_json::from_str(&line)?;
            Ok(Self {
                child,
                url: value["url"].as_str().context("url")?.into(),
                hash: value["mailru"].as_str().context("hash")?.into(),
                size,
            })
        }
    }
    impl Drop for RangeServer {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
    fn resolve_with(coordinator: &mut Coordinator, sources: Vec<String>) {
        coordinator.jobs[0].status = Status::Resolving;
        coordinator.running.insert(
            coordinator.jobs[0].id.clone(),
            Running::Resolving(tokio::spawn(async move { Ok(sources) })),
        );
    }
    async fn tick_until(
        coordinator: &mut Coordinator,
        done: impl Fn(&Download) -> bool,
    ) -> Result<()> {
        tokio::time::timeout(Duration::from_secs(30), async {
            while !done(&coordinator.jobs[0]) {
                coordinator.tick().await?;
                ensure!(
                    coordinator.jobs[0].status != Status::Failed,
                    "{:?}",
                    coordinator.jobs[0].error
                );
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            Ok::<_, anyhow::Error>(())
        })
        .await?
    }

    #[tokio::test]
    async fn transfers_resume_after_aria2_crashes_or_hangs_and_restarts_are_bounded() -> Result<()>
    {
        let server = RangeServer::start(6 * 1024 * 1024 + 5, 0.15)?;
        let fixture = recovery::tests::Fixture::start(Vec::new(), &[]).await?;
        let mut job = fixture.job.clone();
        reset_progress(&mut job);
        job.id = "engine-restart".into();
        job.failure = None;
        job.remote.name = "engine.bin".into();
        job.remote.total_bytes = server.size;
        job.remote.checksum = server.hash.clone();
        job.save_path = fixture
            .root
            .path()
            .join("engine.bin")
            .to_string_lossy()
            .into();
        files::create_workspace(&job)?;
        let store = Store::open(&fixture.root.path().join("jobs.sqlite")).await?;
        let engine = Engine::launch(&PathBuf::from(
            std::env::var("CLOUDMAIL_ARIA2").unwrap_or_else(|_| "aria2c".into()),
        ))
        .await?;
        let mut coordinator =
            coordinator(job.clone(), store.clone(), engine, fixture.provider.clone());
        let sources = vec![format!("{}/file", server.url)];
        let kill = |pid: Option<u32>, signal| -> Result<()> {
            let pid = pid.context("aria2 exited")? as libc::pid_t;
            ensure!(unsafe { libc::kill(pid, signal) } == 0, "kill failed");
            Ok(())
        };

        // A crash during a transfer restarts aria2 and keeps the partial data.
        resolve_with(&mut coordinator, sources.clone());
        tick_until(&mut coordinator, |job| job.downloaded_bytes >= 2_500_000).await?;
        let crashed = coordinator.engine.pid();
        kill(crashed, libc::SIGKILL)?;
        tick_until(&mut coordinator, |job| job.status == Status::RetryWaiting).await?;
        assert_ne!(coordinator.engine.pid(), crashed);
        assert_eq!(coordinator.jobs[0].error.as_deref(), Some(ENGINE_RESTARTED));
        assert!(coordinator.jobs[0].retry_at.is_some());
        assert!(coordinator.running.is_empty());
        assert_eq!(store.load().await?[0].status, Status::RetryWaiting);

        // The next transfer continues from the saved segment map.
        resolve_with(&mut coordinator, sources.clone());
        tick_until(&mut coordinator, |job| job.status == Status::Downloading).await?;
        assert!(coordinator.jobs[0].downloaded_bytes > 0);
        assert!(coordinator.jobs[0].error.is_none());

        // Pausing still works when aria2 has died since the last update.
        let crashed = coordinator.engine.pid();
        kill(crashed, libc::SIGKILL)?;
        coordinator
            .handle(Command::Action(job.id.clone(), "pause".into()))
            .await?;
        assert_eq!(coordinator.jobs[0].status, Status::Paused);
        assert_ne!(coordinator.engine.pid(), crashed);

        resolve_with(&mut coordinator, sources);
        tick_until(&mut coordinator, |job| job.status == Status::Completed).await?;
        assert_eq!(std::fs::metadata(&job.save_path)?.len(), server.size);
        assert!(coordinator.jobs[0].verified_at.is_some());
        assert!(!files::workspace(&job).exists());

        // A hung process is replaced too.
        let hung = coordinator.engine.pid();
        kill(hung, libc::SIGSTOP)?;
        coordinator.restart_engine(anyhow::anyhow!("hung")).await?;
        assert_ne!(coordinator.engine.pid(), hung);
        assert!(coordinator.engine.rpc("getVersion", vec![]).await.is_ok());

        // Repeated failures within the window stop the service.
        assert_eq!(coordinator.engine_restarts.len(), 3);
        for _ in 0..2 {
            coordinator.restart_engine(anyhow::anyhow!("crash")).await?;
        }
        assert!(
            coordinator
                .restart_engine(anyhow::anyhow!("crash"))
                .await
                .is_err()
        );
        coordinator.engine.shutdown().await;
        Ok(())
    }

    #[tokio::test]
    async fn rename_publication_resumes_after_interruptions_and_keeps_other_files() -> Result<()> {
        let original = recovery::tests::random_data(64 * 1024 + 7);
        let fixture = recovery::tests::Fixture::start(original.clone(), &original).await?;
        let job = fixture.job.clone();
        let destination = PathBuf::from(&job.save_path);
        let record = files::workspace(&job).join("publish.json");
        let token = || -> Result<String> {
            let value: serde_json::Value = serde_json::from_slice(&std::fs::read(&record)?)?;
            Ok(value["token"].as_str().context("token")?.to_owned())
        };

        files::publish_by_rename(&job)?;
        assert_eq!(std::fs::read(&destination)?, original);
        assert!(!files::part(&job).exists());
        assert!(files::published_by_rename(&job)?);
        files::finalize(&job)?;
        assert_eq!(std::fs::read(&destination)?, original);

        // Interrupted after reserving the final name: only the reservation is replaced.
        std::fs::rename(&destination, files::part(&job))?;
        std::fs::write(&destination, token()?)?;
        assert!(!files::published_by_rename(&job)?);
        files::finalize(&job)?;
        assert_eq!(std::fs::read(&destination)?, original);
        assert!(!files::part(&job).exists());

        // Another program's file, even one that looks like a reservation, is kept.
        std::fs::rename(&destination, files::part(&job))?;
        for foreign in [
            b"keep me".to_vec(),
            format!("cloud-mail-downloader reservation {} other\n", job.id).into_bytes(),
        ] {
            std::fs::write(&destination, &foreign)?;
            assert!(files::finalize(&job).is_err());
            assert!(files::cleanup_staging(&job).is_err());
            assert_eq!(std::fs::read(&destination)?, foreign);
            assert_eq!(std::fs::read(files::part(&job))?, original);
        }
        std::fs::remove_file(&destination)?;
        // A wrong size after the move does not count as this download's file.
        files::publish_by_rename(&job)?;
        let mut short = job.clone();
        short.remote.total_bytes += 1;
        assert!(!files::published_by_rename(&short)?);
        assert!(files::cleanup_staging(&short).is_err());

        // A restart after the move completes the job without the source.
        let store = Store::open(&fixture.root.path().join("jobs.sqlite")).await?;
        let engine = Engine::launch(&PathBuf::from(
            std::env::var("CLOUDMAIL_ARIA2").unwrap_or_else(|_| "aria2c".into()),
        ))
        .await?;
        let mut resumed = job.clone();
        resumed.status = Status::Resolving;
        let mut coordinator = coordinator(resumed, store.clone(), engine, fixture.provider.clone());
        coordinator.running.insert(
            job.id.clone(),
            Running::Resolving(tokio::spawn(async { bail!("Mail.ru is unavailable") })),
        );
        tokio::time::timeout(Duration::from_secs(5), async {
            while coordinator.jobs[0].status != Status::Completed {
                coordinator.tick().await?;
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            Ok::<_, anyhow::Error>(())
        })
        .await??;
        assert_eq!(std::fs::read(&destination)?, original);
        assert!(!files::workspace(&job).exists());
        assert_eq!(store.load().await?[0].status, Status::Completed);
        coordinator.engine.shutdown().await;

        // A fresh transfer drops the record of an earlier publication.
        let mut other = job.clone();
        other.id = "other-job".into();
        other.save_path = fixture
            .root
            .path()
            .join("other.bin")
            .to_string_lossy()
            .into();
        other.restart_required = true;
        files::create_workspace(&other)?;
        std::fs::write(files::part(&other), b"stale")?;
        std::fs::write(
            files::workspace(&other).join("publish.json"),
            br#"{"token":"x"}"#,
        )?;
        files::reset_corrupt_transfer(&other)?;
        assert!(!files::workspace(&other).join("publish.json").exists());
        Ok(())
    }

    /// A mounted disk image, detached on drop.
    #[cfg(target_os = "macos")]
    struct DiskImage {
        mount: PathBuf,
        _root: tempfile::TempDir,
    }
    #[cfg(target_os = "macos")]
    impl DiskImage {
        fn attach(filesystem: &str) -> Result<Self> {
            let root = tempfile::tempdir()?;
            let image = root.path().join("volume.dmg");
            let mount = root.path().join("mount");
            std::fs::create_dir(&mount)?;
            let run = |args: &[&std::ffi::OsStr]| -> Result<()> {
                let status = std::process::Command::new("/usr/bin/hdiutil")
                    .args(args)
                    .stdout(std::process::Stdio::null())
                    .status()?;
                ensure!(status.success(), "hdiutil failed: {args:?}");
                Ok(())
            };
            run(&[
                "create".as_ref(),
                "-quiet".as_ref(),
                "-size".as_ref(),
                "40m".as_ref(),
                "-fs".as_ref(),
                filesystem.as_ref(),
                "-volname".as_ref(),
                "CMDTEST".as_ref(),
                image.as_os_str(),
            ])?;
            run(&[
                "attach".as_ref(),
                "-quiet".as_ref(),
                "-nobrowse".as_ref(),
                "-mountpoint".as_ref(),
                mount.as_os_str(),
                image.as_os_str(),
            ])?;
            Ok(Self { mount, _root: root })
        }
    }
    #[cfg(target_os = "macos")]
    impl Drop for DiskImage {
        fn drop(&mut self) {
            let _ = std::process::Command::new("/usr/bin/hdiutil")
                .args(["detach".as_ref(), "-force".as_ref(), self.mount.as_os_str()])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn verified_downloads_are_published_on_volumes_without_hard_links() -> Result<()> {
        let original = recovery::tests::random_data(2 * 1024 * 1024 + 123);
        let fixture = recovery::tests::Fixture::start(original.clone(), &original).await?;
        for filesystem in ["ExFAT", "MS-DOS"] {
            let volume = DiskImage::attach(filesystem)?;
            let probe = volume.mount.join("probe");
            std::fs::write(&probe, b"x")?;
            assert!(
                std::fs::hard_link(&probe, volume.mount.join("alias")).is_err(),
                "{filesystem} unexpectedly supports hard links"
            );
            std::fs::remove_file(&probe)?;

            let mut job = fixture.job.clone();
            reset_progress(&mut job);
            job.status = Status::Resolving;
            job.save_directory = volume.mount.to_string_lossy().into();
            job.save_path = volume.mount.join(&job.remote.name).to_string_lossy().into();
            files::create_workspace(&job)?;
            let store =
                Store::open(&fixture.root.path().join(format!("{filesystem}.sqlite"))).await?;
            let engine = Engine::launch(&PathBuf::from(
                std::env::var("CLOUDMAIL_ARIA2").unwrap_or_else(|_| "aria2c".into()),
            ))
            .await?;
            let mut coordinator =
                coordinator(job.clone(), store.clone(), engine, fixture.provider.clone());
            let sources = fixture.sources.clone();
            coordinator.running.insert(
                job.id.clone(),
                Running::Resolving(tokio::spawn(async move { Ok(sources) })),
            );
            tokio::time::timeout(Duration::from_secs(20), async {
                while coordinator.jobs[0].status != Status::Completed {
                    coordinator.tick().await?;
                    ensure!(
                        coordinator.jobs[0].status != Status::Failed,
                        "{filesystem}: {:?}",
                        coordinator.jobs[0].error
                    );
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                Ok::<_, anyhow::Error>(())
            })
            .await??;
            assert_eq!(std::fs::read(&job.save_path)?, original, "{filesystem}");
            assert!(!files::workspace(&job).exists(), "{filesystem}");
            assert!(coordinator.jobs[0].verified_at.is_some());
            coordinator.engine.shutdown().await;
        }
        Ok(())
    }

    #[tokio::test]
    async fn checksum_retry_replaces_corrupt_data_and_verifies_the_new_transfer() -> Result<()> {
        let root = tempfile::tempdir()?;
        let value = serde_json::json!({
            "id":"checksum-retry", "publicId":"a/b", "name":"fixture.bin",
            "kind":"document", "totalBytes":21,
            "checksum":"17EA5D5D2C6EF923CA45E14E5F226F80384C86B2",
            "status":"verifying", "downloadedBytes":21, "sessionBytes":21,
            "bytesPerSecond":0, "activeSeconds":1, "pieceBytes":1048576,
            "completedPieces":1, "parallelConnections":0, "maxConnections":4,
            "addedAt":0, "downloadedAt":0, "verifiedAt":null,
            "verificationProgress":0, "failure":null, "error":null,
            "savePath":root.path().join("fixture.bin"), "saveDirectory":root.path(),
            "comment":"keep this note", "attempts":7, "retryAt":null
        });
        // Old queue records have neither retry field.
        let job: Download = serde_json::from_value(value)?;
        assert_eq!(job.checksum_retries, 0);
        assert!(!job.restart_required);
        files::create_workspace(&job)?;
        std::fs::write(files::part(&job), b"b".repeat(21))?;
        let map = files::workspace(&job).join("download.part.aria2");
        std::fs::write(&map, b"old segment map")?;
        let other = root.path().join("other-download.part");
        std::fs::write(&other, b"do not touch")?;
        let store = Store::open(&root.path().join("jobs.sqlite")).await?;
        let engine = Engine::launch(&PathBuf::from(
            std::env::var("CLOUDMAIL_ARIA2").unwrap_or_else(|_| "aria2c".into()),
        ))
        .await?;
        let mut coordinator = Coordinator {
            view: Arc::new(RwLock::new(vec![job.clone()])),
            stats: Arc::new(RwLock::new(Stats::new(now()))),
            jobs: vec![job],
            store: store.clone(),
            engine,
            provider: Provider::new()?,
            running: HashMap::new(),
            // Prepared sources below bypass the public provider; no internet.
            settings: Default::default(),
            max_active_override: Some(0),
            engine_restarts: Vec::new(),
        };
        coordinator.verify(0);
        tokio::time::timeout(Duration::from_secs(5), async {
            while coordinator.jobs[0].status != Status::RetryWaiting {
                coordinator.tick().await?;
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            Ok::<_, anyhow::Error>(())
        })
        .await??;
        let saved = store.load().await?.remove(0);
        assert!(saved.restart_required);
        assert_eq!(saved.checksum_retries, 1);
        assert!(saved.retry_at.unwrap() > now());
        assert_eq!(std::fs::read(files::part(&saved))?, b"b".repeat(21));
        let mut wrong_owner = saved.clone();
        wrong_owner.id = "unrelated-job".into();
        assert!(files::reset_corrupt_transfer(&wrong_owner).is_err());
        std::fs::write(&saved.save_path, b"keep existing destination")?;
        assert!(files::reset_corrupt_transfer(&saved).is_err());
        assert_eq!(
            std::fs::read(&saved.save_path)?,
            b"keep existing destination"
        );
        std::fs::remove_file(&saved.save_path)?;
        std::fs::remove_file(&map)?;
        std::os::unix::fs::symlink(&other, &map)?;
        assert!(files::reset_corrupt_transfer(&saved).is_err());
        assert_eq!(std::fs::read(files::part(&saved))?, b"b".repeat(21));
        assert_eq!(std::fs::read(&other)?, b"do not touch");
        std::fs::remove_file(&map)?;
        std::fs::write(&map, b"old segment map")?;

        coordinator
            .handle(Command::Action(saved.id.clone(), "pause".into()))
            .await?;
        assert_eq!(coordinator.jobs[0].status, Status::Paused);
        coordinator
            .handle(Command::Action(saved.id.clone(), "resume".into()))
            .await?;
        assert!(coordinator.jobs[0].restart_required);
        assert_eq!(coordinator.jobs[0].checksum_retries, 1);

        // A crash after deleting the bad data leaves a durable restart marker.
        files::reset_corrupt_transfer(&saved)?;
        files::reset_corrupt_transfer(&saved)?;
        assert!(!files::part(&saved).exists());
        assert!(!map.exists());
        assert!(store.load().await?[0].restart_required);

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}/file", listener.local_addr()?);
        let app = Router::new().route(
            "/file",
            get(|| async {
                Response::builder()
                    .status(206)
                    .header("Content-Range", "bytes 0-20/21")
                    .header("Accept-Ranges", "bytes")
                    .body(Body::from(b"a".repeat(21)))
                    .unwrap()
            }),
        );
        let server = tokio::spawn(async move { axum::serve(listener, app).await });
        coordinator.running.insert(
            saved.id.clone(),
            Running::Resolving(tokio::spawn(async move { Ok(vec![url]) })),
        );
        tokio::time::timeout(Duration::from_secs(10), async {
            while coordinator.jobs[0].status != Status::Completed {
                coordinator.tick().await?;
                ensure!(
                    coordinator.jobs[0].status != Status::Failed,
                    "{:?}",
                    coordinator.jobs[0].error
                );
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            Ok::<_, anyhow::Error>(())
        })
        .await??;
        assert_eq!(std::fs::read(&saved.save_path)?, b"a".repeat(21));
        assert_eq!(std::fs::read(&other)?, b"do not touch");
        assert!(!coordinator.jobs[0].restart_required);
        assert!(coordinator.jobs[0].verified_at.is_some());
        assert_eq!(coordinator.jobs[0].comment, "keep this note");

        coordinator.retry_checksum(0).await?;
        assert_eq!(coordinator.jobs[0].checksum_retries, 2);
        coordinator.retry_checksum(0).await?;
        assert_eq!(coordinator.jobs[0].status, Status::Failed);
        // Even a retry marker must not authorize deleting a published file.
        assert!(files::reset_corrupt_transfer(&coordinator.jobs[0]).is_err());
        assert_eq!(std::fs::read(&saved.save_path)?, b"a".repeat(21));
        coordinator.engine.shutdown().await;
        server.abort();
        Ok(())
    }
}
