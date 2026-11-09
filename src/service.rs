use crate::{
    checksum,
    engine::Engine,
    files,
    model::{Download, Status, now},
    provider::Provider,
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
    #[serde(default = "default_connections")]
    pub connections: u32,
}
fn default_connections() -> u32 {
    8
}
pub enum Command {
    Add(Add),
    Action(String, String),
    Comment(String, String),
    Remove(String),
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
    pub async fn start(
        store: Store,
        engine: Engine,
        provider: Provider,
        max_active: usize,
    ) -> Result<(Self, JoinHandle<Result<()>>)> {
        let mut jobs = store.load().await?;
        for job in &mut jobs {
            // Resume is explicit after a service restart, as in the native app.
            if job.status.busy() {
                job.status = Status::Paused;
            }
            job.bytes_per_second = 0;
            job.parallel_connections = 0;
            job.session_bytes = 0;
            store.save(job).await?;
        }
        let jobs = Arc::new(RwLock::new(jobs));
        let stats = Arc::new(RwLock::new(Stats::new(now())));
        let (tx, rx) = mpsc::channel(32);
        let service = Self {
            jobs: jobs.clone(),
            stats: stats.clone(),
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
            max_active,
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
}
struct Coordinator {
    jobs: Vec<Download>,
    view: Arc<RwLock<Vec<Download>>>,
    stats: Arc<RwLock<Stats>>,
    store: Store,
    engine: Engine,
    provider: Provider,
    running: HashMap<String, Running>,
    max_active: usize,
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
                    *self.view.write().await=self.jobs.clone();
                    let _=request.reply.send(result);
                }
                _=timer.tick() => {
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
                Running::Transfer { gid, .. } => {
                    if let Err(error) = self.engine.discard(&gid).await {
                        self.running
                            .insert(id.into(), Running::Transfer { gid, last: 0 });
                        return Err(error);
                    }
                }
                Running::Verify { task, cancel, .. } => {
                    cancel.cancel();
                    let _ = task.await;
                }
            }
        }
        Ok(())
    }
    async fn handle(&mut self, command: Command) -> Result<()> {
        match command {
            Command::Add(add) => {
                ensure!(
                    (1..=16).contains(&add.connections),
                    "Connections must be between 1 and 16"
                );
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
                    max_connections: add.connections,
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
                        // A checksum failure is rechecked, never silently redownloaded.
                        self.jobs[i].status = Status::Queued;
                        self.jobs[i].failure = None;
                        self.jobs[i].error = None;
                        self.jobs[i].attempts = 0;
                        self.jobs[i].retry_at = None;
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
                    match task.await? {
                        Ok(sources) => {
                            if let Err(e) = files::check_workspace(&self.jobs[i]) {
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
                                // An uncertain add could have created a writer. End the service;
                                // kill_on_drop stops aria2 before launchd can start a replacement.
                                Err(e) => {
                                    return Err(e.context(
                                        "Uncertain aria2 add; service must stop before retry",
                                    ));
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
                            self.running.insert(id, Running::Transfer { gid, last });
                            return Err(e.context("aria2 is unresponsive"));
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
                            self.engine.discard(&gid).await?;
                            self.store.save(&self.jobs[i]).await?;
                            self.verify(i);
                        }
                        Some("error" | "removed") => {
                            self.engine.discard(&gid).await?;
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
                        Ok(()) => match files::finalize(&self.jobs[i]) {
                            Ok(()) => {
                                self.jobs[i].status = Status::Completed;
                                self.jobs[i].verified_at = Some(now());
                                self.jobs[i].verification_progress = 1.;
                                self.jobs[i].downloaded_bytes = self.jobs[i].remote.total_bytes;
                                self.jobs[i].error = None;
                                self.store.save(&self.jobs[i]).await?;
                                // Completed state is durable before staging moves to Trash.
                                if let Err(e) = files::trash(&files::workspace(&self.jobs[i])) {
                                    tracing::warn!(error=%e,"Verified file saved; staging cleanup failed");
                                }
                            }
                            Err(e) => self.fail(i, "storage", e.to_string()).await?,
                        },
                        Err(e) => {
                            let kind = if e.to_string().contains("Checksum mismatch") {
                                "checksum"
                            } else {
                                "storage"
                            };
                            self.fail(i, kind, e.to_string()).await?;
                        }
                    }
                }
            }
        }
        for i in 0..self.jobs.len() {
            if self.running.len() >= self.max_active {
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
