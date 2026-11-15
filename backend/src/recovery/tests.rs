use super::*;
const CHUNK: usize = 1024 * 1024;

#[tokio::test]
#[ignore = "Requires CLOUDMAIL_RECOVERY_FIXTURE and CLOUDMAIL_RECOVERY_LINK for a verified file of at least 4 MiB; uses real Mail.ru access"]
async fn live_mailru_repair_of_a_damaged_local_copy() -> Result<()> {
    let _ = tracing_subscriber::fmt()
        .with_env_filter("cloud_mail_downloader=debug")
        .with_test_writer()
        .try_init();
    let path =
        std::env::var_os("CLOUDMAIL_RECOVERY_FIXTURE").context("Set CLOUDMAIL_RECOVERY_FIXTURE")?;
    let original = fs::read(path)?;
    ensure!(
        original.len() >= 4 * CHUNK,
        "Live recovery fixture must be at least 4 MiB"
    );
    let link = std::env::var("CLOUDMAIL_RECOVERY_LINK").context("Set CLOUDMAIL_RECOVERY_LINK")?;
    let provider = Provider::new()?;
    let remote = provider.resolve(&link).await?;
    ensure!(
        original.len() as u64 == remote.total_bytes,
        "Unexpected acceptance file size"
    );
    let actual = checksum::digest_reader(
        &mut original.as_slice(),
        original.len() as u64,
        &CancellationToken::new(),
        &AtomicU64::new(0),
    )?;
    ensure!(
        actual == remote.checksum,
        "Acceptance input must be independently verified"
    );
    let mut damaged = original.clone();
    let offset = 3 * CHUNK + 12345;
    damaged.copy_within(offset - DUPLICATE_BYTES..offset, offset);
    ensure!(
        damaged != original,
        "The selected input region is already repeated"
    );
    let mut fixture = Fixture::start(original.clone(), &damaged).await?;
    // This is an isolated temporary workspace, never the user's queued file.
    fixture.job.remote = remote;
    fs::write(
        files::workspace(&fixture.job).join("identity.json"),
        serde_json::to_vec(&serde_json::json!({"id":fixture.job.id,"remote":fixture.job.remote}))?,
    )?;
    let outcome = attempt(
        fixture.job.clone(),
        provider,
        fixture.root.path().join("recovery"),
        CancellationToken::new(),
        Arc::new(AtomicU64::new(0)),
    )
    .await?;
    assert_eq!(
        outcome,
        Outcome::Repaired {
            regions: 1,
            bytes: DUPLICATE_BYTES
        }
    );
    assert_eq!(fixture.bytes()?, original);
    println!(
        "Real Mail.ru recovery: replaced one unaligned 32 KiB region; full checksum matched, original bytes backed up."
    );
    Ok(())
}
use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Response},
    routing::get,
};
use std::io::Write;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicUsize},
};

pub(crate) struct Fixture {
    pub root: tempfile::TempDir,
    pub job: Download,
    pub provider: Provider,
    pub sources: Vec<String>,
    requests: Arc<Mutex<Vec<Region>>>,
    mode: Arc<AtomicUsize>,
    changed: Arc<AtomicBool>,
    metadata_calls: Arc<AtomicUsize>,
    server: tokio::task::JoinHandle<io::Result<()>>,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.server.abort();
    }
}
impl Fixture {
    pub(crate) async fn start(original: Vec<u8>, damaged: &[u8]) -> Result<Self> {
        let root = tempfile::tempdir()?;
        let hash = checksum::digest_reader(
            &mut original.as_slice(),
            original.len() as u64,
            &CancellationToken::new(),
            &AtomicU64::new(0),
        )?;
        let job: Download = serde_json::from_value(serde_json::json!({
            "id":"recovery-fixture", "publicId":"a/b", "name":"arbitrary.bin", "kind":"document",
            "totalBytes":original.len(), "checksum":hash, "status":"repairing",
            "downloadedBytes":original.len(), "sessionBytes":0, "bytesPerSecond":0,
            "activeSeconds":1, "pieceBytes":1048576, "completedPieces":1,
            "parallelConnections":0,"maxConnections":4,"addedAt":0,"downloadedAt":0,
            "verifiedAt":null,"verificationProgress":0,"failure":"checksum","error":null,
            "savePath":root.path().join("arbitrary.bin"),"saveDirectory":root.path(),
            "comment":"retained", "attempts":0,"retryAt":null
        }))?;
        files::create_workspace(&job)?;
        fs::write(files::part(&job), damaged)?;
        let requests = Arc::new(Mutex::new(Vec::new()));
        let mode = Arc::new(AtomicUsize::new(0));
        let changed = Arc::new(AtomicBool::new(false));
        let metadata_calls = Arc::new(AtomicUsize::new(0));
        let source = Arc::new(original);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}", listener.local_addr()?);
        let remote = job.remote.clone();
        let app = Router::new().route("/folder", get({
            let changed = changed.clone();
            let metadata_calls = metadata_calls.clone();
            move || {
                let remote = remote.clone(); let changed = changed.clone(); let calls = metadata_calls.clone();
                async move {
                    let previous = calls.fetch_add(1, Ordering::Relaxed);
                    axum::Json(serde_json::json!({"status":200,"body":{"kind":"file","name":remote.name,"size":remote.total_bytes,"hash":if changed.load(Ordering::Relaxed) && previous > 0 { "F".repeat(40) } else { remote.checksum }}}))
                }
            }
        })).route("/data", get({
            let requests = requests.clone(); let mode = mode.clone();
            move |headers: HeaderMap| {
                let source = source.clone(); let requests = requests.clone(); let mode = mode.clone();
                async move {
                    let raw = headers.get("Range").unwrap().to_str().unwrap();
                    let (start, end) = raw.strip_prefix("bytes=").unwrap().split_once('-').unwrap();
                    let start: usize = start.parse().unwrap(); let end: usize = end.parse().unwrap();
                    let request_index = {
                        let mut seen = requests.lock().unwrap();
                        seen.push(Region { start:start as u64, end:end as u64+1 });
                        seen.len()
                    };
                    let mode = mode.load(Ordering::Relaxed);
                        if mode == 9 {
                            return Response::builder().status(302).header("Location", "http://127.0.0.1:9/forbidden").body(Body::empty()).unwrap();
                        }
                    if mode == 8 { tokio::time::sleep(Duration::from_secs(10)).await; }
                    let mut data = source[start..=end].to_vec();
                    if mode == 3 { data.pop(); }
                    if (mode == 4 && request_index % 2 == 0) || mode == 7 { data[0] ^= 0x55; }
                    let mut response = Response::builder()
                        .status(if mode == 1 { 200 } else { 206 })
                        .header("Content-Range", format!("bytes {}-{end}/{}", if mode == 2 { start+1 } else { start }, source.len()));
                    if mode == 5 { response = response.header("Content-Encoding", "gzip"); }
                    response.body(Body::from(data)).unwrap()
                }
            }
        }));
        let server = tokio::spawn(async move { axum::serve(listener, app).await });
        Ok(Self {
            root,
            job,
            provider: Provider::with_root(&url)?,
            sources: vec![format!("{url}/data")],
            requests,
            mode,
            changed,
            metadata_calls,
            server,
        })
    }
    async fn repair(&self) -> Result<Outcome> {
        attempt_with_sources(
            self.job.clone(),
            self.provider.clone(),
            self.root.path().join("recovery"),
            CancellationToken::new(),
            Arc::new(AtomicU64::new(0)),
            self.sources.clone(),
        )
        .await
    }
    fn bytes(&self) -> Result<Vec<u8>> {
        Ok(fs::read(files::part(&self.job))?)
    }
}

#[tokio::test]
async fn repairs_multiple_unaligned_regions_without_zip_or_low_priority_requests() -> Result<()> {
    let mut original = random_data(4 * CHUNK);
    original[3 * CHUNK..3 * CHUNK + 100_000].fill(0);
    let mut damaged = original.clone();
    for start in [CHUNK - 17, 2 * CHUNK + 777] {
        damaged.copy_within(start - DUPLICATE_BYTES..start, start);
    }
    let fixture = Fixture::start(original.clone(), &damaged).await?;
    assert_eq!(
        fixture.repair().await?,
        Outcome::Repaired {
            regions: 2,
            bytes: 2 * DUPLICATE_BYTES
        }
    );
    assert_eq!(fixture.bytes()?, original);
    assert!(!Path::new(&fixture.job.save_path).exists());
    let requests = fixture.requests.lock().unwrap();
    assert_eq!(requests.len(), 4);
    assert!(requests.iter().all(|r| r.end < 3 * CHUNK as u64));
    let owner = fixture.root.path().join("recovery").join(&fixture.job.id);
    let backup = fs::read_dir(owner)?.next().unwrap()?.path();
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(backup.join("repair.json"))?)?;
    assert_eq!(manifest["patches"].as_array().unwrap().len(), 2);
    for p in manifest["patches"].as_array().unwrap() {
        assert_eq!(
            fs::read(backup.join(p["original"].as_str().unwrap()))?.len(),
            DUPLICATE_BYTES
        );
    }
    Ok(())
}

#[tokio::test]
async fn zero_candidates_are_used_only_after_normal_repairs_fail_the_full_hash() -> Result<()> {
    let mut original = random_data(3 * CHUNK);
    let zero_damage = 2 * CHUNK + 567;
    original[zero_damage - DUPLICATE_BYTES..zero_damage].fill(0);
    let mut damaged = original.clone();
    let ordinary_damage = CHUNK - 100;
    damaged.copy_within(
        ordinary_damage - DUPLICATE_BYTES..ordinary_damage,
        ordinary_damage,
    );
    damaged.copy_within(zero_damage - DUPLICATE_BYTES..zero_damage, zero_damage);
    let fixture = Fixture::start(original.clone(), &damaged).await?;
    assert_eq!(
        fixture.repair().await?,
        Outcome::Repaired {
            regions: 2,
            bytes: 2 * DUPLICATE_BYTES
        }
    );
    assert_eq!(fixture.bytes()?, original);
    let requests = fixture.requests.lock().unwrap();
    assert_eq!(requests.len(), 4);
    assert!(requests[..2].iter().all(|r| r.end < 2 * CHUNK as u64));
    assert!(requests[2..].iter().all(|r| r.start > 2 * CHUNK as u64));
    Ok(())
}

#[tokio::test]
async fn network_budget_does_not_expire_during_local_checksum_work() -> Result<()> {
    let original = random_data(2 * CHUNK);
    let mut damaged = original.clone();
    let start = CHUNK - 99;
    damaged.copy_within(start - DUPLICATE_BYTES..start, start);
    let fixture = Fixture::start(original, &damaged).await?;
    let cancel = CancellationToken::new();
    let progress = AtomicU64::new(0);
    let file = Arc::new(File::open(files::part(&fixture.job))?);
    let region = Region {
        start: start as u64,
        end: (start + DUPLICATE_BYTES) as u64,
    };
    let mut fetcher = Fetcher {
        provider: &fixture.provider,
        sources: &fixture.sources,
        file,
        size: damaged.len() as u64,
        cancel: &cancel,
        progress: &progress,
        requests: 0,
        charged: 0,
        remaining: Duration::from_secs(2),
    };
    assert_eq!(fetcher.collect(&[region], 0).await?.len(), 1);
    tokio::time::sleep(Duration::from_millis(2100)).await;
    assert_eq!(fetcher.collect(&[region], 0).await?.len(), 1);
    Ok(())
}

#[tokio::test]
async fn repairs_regions_at_the_earliest_offset_and_exact_end_of_file() -> Result<()> {
    let original = random_data(300_123);
    let mut damaged = original.clone();
    for start in [DUPLICATE_BYTES, original.len() - DUPLICATE_BYTES] {
        damaged.copy_within(start - DUPLICATE_BYTES..start, start);
    }
    let fixture = Fixture::start(original.clone(), &damaged).await?;
    assert_eq!(
        fixture.repair().await?,
        Outcome::Repaired {
            regions: 2,
            bytes: 2 * DUPLICATE_BYTES
        }
    );
    assert_eq!(fixture.bytes()?, original);
    Ok(())
}

#[tokio::test]
async fn recovery_refuses_published_symlinked_shared_or_changed_staging() -> Result<()> {
    let original = random_data(2 * CHUNK);
    let mut damaged = original.clone();
    let start = CHUNK - 99;
    damaged.copy_within(start - DUPLICATE_BYTES..start, start);
    let fixture = Fixture::start(original, &damaged).await?;
    fs::write(&fixture.job.save_path, b"keep published file")?;
    assert!(fixture.repair().await.is_err());
    assert_eq!(fs::read(&fixture.job.save_path)?, b"keep published file");
    fs::remove_file(&fixture.job.save_path)?;
    let part = files::part(&fixture.job);
    let alias = fixture.root.path().join("unrelated-hardlink");
    fs::hard_link(&part, &alias)?;
    assert!(fixture.repair().await.is_err());
    assert_eq!(fs::read(&alias)?, damaged);
    fs::remove_file(&alias)?;
    fs::rename(&part, &alias)?;
    std::os::unix::fs::symlink(&alias, &part)?;
    assert!(fixture.repair().await.is_err());
    assert_eq!(fs::read(&alias)?, damaged);
    fs::remove_file(&part)?;
    fs::rename(&alias, &part)?;
    let file = OpenOptions::new().read(true).write(true).open(&part)?;
    let before = Snapshot::read(&file)?;
    file.write_all_at(b"changed", 99)?;
    assert!(before.unchanged(&file).is_err());
    assert!(!fixture.root.path().join("recovery").exists());
    Ok(())
}

#[tokio::test]
async fn legitimate_repeats_and_incomplete_repair_plans_never_modify_the_file() -> Result<()> {
    let mut original = random_data(2 * CHUNK);
    let start = CHUNK + 111;
    original.copy_within(start - DUPLICATE_BYTES..start, start);
    let mut damaged = original.clone();
    damaged[777] ^= 0x55;
    let fixture = Fixture::start(original, &damaged).await?;
    assert_eq!(fixture.repair().await?, Outcome::Unavailable);
    assert_eq!(fixture.bytes()?, damaged);
    assert!(!fixture.root.path().join("recovery").exists());
    // A valid patch for one observed repeat is insufficient if another
    // unrelated corrupt byte remains elsewhere in the file.
    let original = random_data(2 * CHUNK);
    let mut damaged = original.clone();
    damaged.copy_within(start - DUPLICATE_BYTES..start, start);
    damaged[777] ^= 0x55;
    let fixture = Fixture::start(original, &damaged).await?;
    assert_eq!(fixture.repair().await?, Outcome::Unavailable);
    assert_eq!(fixture.bytes()?, damaged);
    assert!(!fixture.root.path().join("recovery").exists());
    Ok(())
}

#[tokio::test]
async fn rejects_bad_ranges_unstable_payloads_and_source_changes() -> Result<()> {
    let original = random_data(2 * CHUNK);
    let mut damaged = original.clone();
    let start = CHUNK - 777;
    damaged.copy_within(start - DUPLICATE_BYTES..start, start);
    let fixture = Fixture::start(original, &damaged).await?;
    for mode in [1, 2, 3, 4, 5, 7, 9] {
        fixture.mode.store(mode, Ordering::Relaxed);
        assert_eq!(fixture.repair().await?, Outcome::Unavailable, "mode {mode}");
        assert_eq!(fixture.bytes()?, damaged);
        assert!(!fixture.root.path().join("recovery").exists());
    }
    fixture.mode.store(0, Ordering::Relaxed);
    fixture.metadata_calls.store(0, Ordering::Relaxed);
    fixture.changed.store(true, Ordering::Relaxed);
    assert!(fixture.repair().await.is_err());
    assert_eq!(fixture.bytes()?, damaged);
    assert!(!fixture.root.path().join("recovery").exists());
    Ok(())
}

#[tokio::test]
async fn cancellation_during_a_range_request_waits_for_workers_and_keeps_staging() -> Result<()> {
    let original = random_data(2 * CHUNK);
    let mut damaged = original.clone();
    let start = CHUNK - 777;
    damaged.copy_within(start - DUPLICATE_BYTES..start, start);
    let fixture = Fixture::start(original, &damaged).await?;
    fixture.mode.store(8, Ordering::Relaxed);
    let cancel = CancellationToken::new();
    let task = tokio::spawn(attempt_with_sources(
        fixture.job.clone(),
        fixture.provider.clone(),
        fixture.root.path().join("recovery"),
        cancel.clone(),
        Arc::new(AtomicU64::new(0)),
        fixture.sources.clone(),
    ));
    tokio::time::timeout(Duration::from_secs(3), async {
        while fixture.requests.lock().unwrap().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await?;
    cancel.cancel();
    let _ = tokio::time::timeout(Duration::from_secs(1), task).await??;
    assert_eq!(fixture.bytes()?, damaged);
    assert!(!fixture.root.path().join("recovery").exists());
    Ok(())
}

pub(crate) fn random_data(size: usize) -> Vec<u8> {
    let mut state = 0x9e3779b97f4a7c15u64;
    (0..size)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as u8
        })
        .collect()
}

#[test]
fn finds_unaligned_and_cross_chunk_duplicates_with_separate_zero_priority() -> Result<()> {
    let mut data = random_data(4 * CHUNK);
    let damaged = [55_770, CHUNK - 17, 2 * CHUNK + 777];
    for &start in &damaged {
        data.copy_within(start - DUPLICATE_BYTES..start, start);
    }
    data[3 * CHUNK..3 * CHUNK + 100_000].fill(0);
    let mut file = tempfile::tempfile()?;
    file.write_all(&data)?;
    let result = scan(
        &file,
        data.len() as u64,
        &CancellationToken::new(),
        &AtomicU64::new(0),
    )?;
    for start in damaged {
        assert!(
            result
                .normal
                .iter()
                .any(|r| r.start <= start as u64 && r.end >= (start + DUPLICATE_BYTES) as u64),
            "{start}: {result:?}"
        );
    }
    assert_eq!(result.low.len(), 1);
    assert!(result.low[0].end >= (3 * CHUNK + 100_000) as u64);
    let cancel = CancellationToken::new();
    cancel.cancel();
    assert!(scan(&file, data.len() as u64, &cancel, &AtomicU64::new(0)).is_err());
    Ok(())
}

#[test]
fn long_zero_runs_have_a_bounded_trailing_probe() -> Result<()> {
    let file = tempfile::tempfile()?;
    file.set_len(5 * CHUNK as u64)?;
    let result = scan(
        &file,
        5 * CHUNK as u64,
        &CancellationToken::new(),
        &AtomicU64::new(0),
    )?;
    assert!(result.normal.is_empty());
    assert_eq!(result.low.len(), 1);
    assert!(result.low[0].end - result.low[0].start <= MAX_RANGE);
    Ok(())
}
