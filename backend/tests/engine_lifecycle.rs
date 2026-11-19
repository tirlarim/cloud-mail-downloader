use anyhow::{Context, Result, ensure};
use cloud_mail_downloader::{
    checksum,
    engine::Engine,
    files,
    model::{Download, RemoteFile, Status},
    store::Store,
};
use std::{
    io::{BufRead, BufReader},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{Arc, atomic::AtomicU64},
    time::Duration,
};
use tokio_util::sync::CancellationToken;

struct Fixture {
    child: Child,
    root: PathBuf,
    url: String,
    hash: String,
    size: u64,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
impl Fixture {
    fn start() -> Result<Self> {
        let root = tempfile::tempdir()?.keep();
        let mut child = Command::new("python3")
            .args([
                "tests/range_fixture.py",
                "--size",
                "8388611",
                "--delay",
                "0.03",
                "--log",
            ])
            .arg(root.join("requests.jsonl"))
            .stdout(Stdio::piped())
            .spawn()?;
        let mut line = String::new();
        BufReader::new(child.stdout.take().context("fixture stdout")?).read_line(&mut line)?;
        let v: serde_json::Value = serde_json::from_str(&line)?;
        Ok(Self {
            child,
            root,
            url: v["url"].as_str().unwrap().into(),
            hash: v["mailru"].as_str().unwrap().into(),
            size: v["size"].as_u64().unwrap(),
        })
    }
    fn job(&self, name: &str) -> Download {
        Download {
            id: uuid::Uuid::new_v4().to_string(),
            remote: RemoteFile {
                public_id: "fixture/file".into(),
                name: name.into(),
                total_bytes: self.size,
                checksum: self.hash.clone(),
                kind: "document".into(),
            },
            status: Status::Queued,
            downloaded_bytes: 0,
            session_bytes: 0,
            bytes_per_second: 0,
            active_seconds: 0.,
            piece_bytes: 1048576,
            completed_pieces: 0,
            parallel_connections: 0,
            max_connections: 4,
            added_at: 0,
            downloaded_at: None,
            verified_at: None,
            verification_progress: 0.,
            failure: None,
            error: None,
            save_path: self.root.join(name).to_string_lossy().into_owned(),
            save_directory: self.root.to_string_lossy().into_owned(),
            comment: String::new(),
            attempts: 0,
            retry_at: None,
            checksum_retries: 0,
            restart_required: false,
        }
    }
}
fn number(v: &serde_json::Value, key: &str) -> u64 {
    v[key].as_str().unwrap().parse().unwrap()
}
async fn wait(engine: &Engine, gid: &str, min: u64, complete: bool) -> Result<serde_json::Value> {
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            let s = engine.snapshot(gid).await?;
            ensure!(s["status"] != "error", "{s}");
            if (complete && s["status"] == "complete")
                || (!complete && number(&s, "completedLength") >= min)
            {
                return Ok(s);
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await?
}
#[tokio::test]
async fn bounded_ranges_resume_restart_integrity_and_publication() -> Result<()> {
    let fixture = Fixture::start()?;
    let executable =
        PathBuf::from(std::env::var("CLOUDMAIL_ARIA2").unwrap_or_else(|_| "aria2c".into()));
    let mut engine = Engine::launch(&executable).await?;
    let mut job = fixture.job("resumed.bin");
    files::create_workspace(&job)?;
    let gid = engine
        .add(
            &job,
            &files::workspace(&job),
            &[format!("{}/file", fixture.url)],
        )
        .await?;
    let snapshot = wait(&engine, &gid, 1_048_576, false).await?;
    job.downloaded_bytes = number(&snapshot, "completedLength");
    ensure!(
        number(&snapshot, "connections") > 1,
        "Expected multiple connections: {snapshot}"
    );
    engine.discard(&gid).await?;
    files::ensure_resumable(&job)?;
    let store = Store::open(&fixture.root.join("jobs.sqlite")).await?;
    store.save(&job).await?;
    assert_eq!(
        store.load().await?[0].downloaded_bytes,
        job.downloaded_bytes
    );
    engine.shutdown().await;
    let mut engine = Engine::launch(&executable).await?;
    let gid = engine
        .add(
            &job,
            &files::workspace(&job),
            &[format!("{}/disconnect", fixture.url)],
        )
        .await?;
    wait(&engine, &gid, 0, true).await?;
    engine.discard(&gid).await?;
    checksum::verify(
        &files::part(&job),
        fixture.size,
        &fixture.hash,
        &CancellationToken::new(),
        &Arc::new(AtomicU64::new(0)),
    )?;
    // Finalization must never overwrite a file created by another program.
    std::fs::write(&job.save_path, b"keep me")?;
    assert!(files::finalize(&job).is_err());
    assert!(files::cleanup_staging(&job).is_err());
    assert!(files::workspace(&job).exists());
    assert_eq!(std::fs::read(&job.save_path)?, b"keep me");
    std::fs::remove_file(&job.save_path)?;
    files::finalize(&job)?;
    files::finalize(&job)?;
    assert_eq!(std::fs::metadata(&job.save_path)?.len(), fixture.size);
    files::cleanup_staging(&job)?;
    assert!(!files::workspace(&job).exists());
    assert_eq!(std::fs::metadata(&job.save_path)?.len(), fixture.size);
    let bad = fixture.job("corrupt.bin");
    files::create_workspace(&bad)?;
    let gid = engine
        .add(
            &bad,
            &files::workspace(&bad),
            &[format!("{}/corrupt", fixture.url)],
        )
        .await?;
    wait(&engine, &gid, 0, true).await?;
    engine.discard(&gid).await?;
    assert!(
        checksum::verify(
            &files::part(&bad),
            fixture.size,
            &fixture.hash,
            &CancellationToken::new(),
            &Arc::new(AtomicU64::new(0))
        )
        .is_err()
    );
    assert!(!std::path::Path::new(&bad.save_path).exists());
    engine.shutdown().await;
    let requests = std::fs::read_to_string(fixture.root.join("requests.jsonl"))?;
    for line in requests.lines() {
        let v: serde_json::Value = serde_json::from_str(line)?;
        let range = v["range"].as_str().unwrap();
        let (start, end) = range
            .strip_prefix("bytes=")
            .context("Missing explicit Range header")?
            .split_once('-')
            .context("Missing Range endpoint")?;
        ensure!(
            !start.is_empty() && !end.is_empty(),
            "Open-ended range: {range}"
        );
        ensure!(
            end.parse::<u64>()? < fixture.size,
            "Out-of-bounds range: {range}"
        );
    }
    println!(
        "Validated {} bounded requests, restart/resume, disconnect, corruption and no-clobber publication",
        requests.lines().count()
    );
    Ok(())
}

#[tokio::test]
async fn more_than_sixteen_files_can_transfer_at_the_same_time() -> Result<()> {
    let fixture = Fixture::start()?;
    let executable =
        PathBuf::from(std::env::var("CLOUDMAIL_ARIA2").unwrap_or_else(|_| "aria2c".into()));
    let mut engine = Engine::launch(&executable).await?;
    let mut gids = Vec::new();
    for index in 0..17 {
        let mut job = fixture.job(&format!("parallel-{index}.bin"));
        job.max_connections = 1;
        files::create_workspace(&job)?;
        gids.push(
            engine
                .add(
                    &job,
                    &files::workspace(&job),
                    &[format!("{}/file", fixture.url)],
                )
                .await?,
        );
    }
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let mut transferring = 0;
            for gid in &gids {
                let snapshot = engine.snapshot(gid).await?;
                if snapshot["status"] == "active" && number(&snapshot, "completedLength") > 0 {
                    transferring += 1;
                }
            }
            if transferring == gids.len() {
                break Ok::<(), anyhow::Error>(());
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await??;
    for gid in &gids {
        engine.discard(gid).await?;
    }
    engine.shutdown().await;
    Ok(())
}
