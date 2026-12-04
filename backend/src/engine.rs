use crate::model::Download;
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use reqwest::Client;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::process::{Child, Command};

pub struct Engine {
    child: Child,
    client: Client,
    endpoint: String,
    secret: String,
    executable: PathBuf,
    /// Directory holding the aria2 process record, when one is kept.
    runtime: Option<PathBuf>,
}
pub fn xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
pub fn metalink(size: u64, sources: &[String]) -> String {
    format!(
        "<?xml version=\"1.0\"?><metalink xmlns=\"urn:ietf:params:xml:ns:metalink\"><file name=\"download.part\"><size>{size}</size>{}</file></metalink>",
        sources
            .iter()
            .map(|url| format!("<url>{}</url>", xml(url)))
            .collect::<String>()
    )
}
impl Engine {
    pub async fn launch_guarded(executable: &Path, runtime: &Path) -> Result<Self> {
        let record = runtime.join("aria2.pid");
        if let Ok(raw) = std::fs::read_to_string(&record)
            && let Ok(pid) = raw.trim().parse::<i32>()
            && pid > 0
        {
            for attempt in 0..100 {
                if unsafe { libc::kill(pid, 0) } != 0 {
                    break;
                }
                let process = std::process::Command::new("/bin/ps")
                    .args(["-p", &pid.to_string(), "-o", "comm="])
                    .output()?;
                if !String::from_utf8_lossy(&process.stdout)
                    .trim()
                    .ends_with("aria2c")
                {
                    break;
                }
                ensure!(
                    attempt < 99,
                    "The previous aria2 writer is still stopping; retry later"
                );
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
        let mut engine = Self::launch(executable).await?;
        std::fs::write(
            record,
            engine.child.id().context("aria2 exited")?.to_string(),
        )?;
        engine.runtime = Some(runtime.to_owned());
        Ok(engine)
    }
    pub async fn launch(executable: &Path) -> Result<Self> {
        for _ in 0..8 {
            let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
            let port = listener.local_addr()?.port();
            drop(listener);
            let secret = uuid::Uuid::new_v4().to_string();
            let mut child = Command::new(executable)
                .args([
                    "--no-conf=true",
                    "--enable-rpc=true",
                    "--rpc-listen-all=false",
                    "--rpc-allow-origin-all=false",
                    &format!("--rpc-listen-port={port}"),
                    &format!("--rpc-secret={secret}"),
                    &format!("--stop-with-process={}", std::process::id()),
                    "--auto-save-interval=1",
                    // The coordinator owns admission. Use aria2's largest count so it
                    // does not impose a separate queue limit in Unlimited mode.
                    &format!("--max-concurrent-downloads={}", i32::MAX),
                    "--summary-interval=0",
                    "--console-log-level=error",
                    "--download-result=hide",
                    "--keep-unfinished-download-result=true",
                    "--max-download-result=100",
                ])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .kill_on_drop(true)
                .spawn()
                .context("Install aria2 (brew install aria2), or set CLOUDMAIL_ARIA2")?;
            let client = Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(15))
                .build()?;
            let engine = Self {
                child,
                client,
                endpoint: format!("http://127.0.0.1:{port}/jsonrpc"),
                secret,
                executable: executable.to_owned(),
                runtime: None,
            };
            for _ in 0..30 {
                if engine.rpc("getVersion", vec![]).await.is_ok() {
                    return Ok(engine);
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            child = engine.child;
            let _ = child.kill().await;
        }
        bail!("Cannot start aria2 RPC")
    }
    pub async fn rpc(&self, method: &str, mut params: Vec<Value>) -> Result<Value> {
        params.insert(0, json!(format!("token:{}", self.secret)));
        let value: Value = self.client.post(&self.endpoint).json(&json!({"jsonrpc":"2.0", "id":"cloudmail", "method":format!("aria2.{method}"), "params":params})).send().await?.error_for_status()?.json().await?;
        ensure!(
            value.get("error").is_none(),
            "aria2 {}: {}",
            method,
            value["error"]
        );
        Ok(value["result"].clone())
    }
    pub async fn add(
        &self,
        job: &Download,
        directory: &Path,
        sources: &[String],
    ) -> Result<String> {
        let options = json!({"dir":directory, "continue":"true", "always-resume":"true", "auto-file-renaming":"false", "allow-overwrite":"false", "allow-piece-length-change":"false", "file-allocation":"none", "split":job.max_connections.to_string(), "max-connection-per-server":job.max_connections.to_string(), "min-split-size":"1M", "max-tries":"3", "retry-wait":"2", "connect-timeout":"15", "timeout":"30", "http-accept-gzip":"false", "http-no-cache":"true", "remote-time":"false", "check-integrity":"false", "follow-metalink":"false", "user-agent":"Mozilla/5.0 (compatible; CloudMailDownloader/2.0)"});
        let result = self
            .rpc(
                "addMetalink",
                vec![
                    json!(STANDARD.encode(metalink(job.remote.total_bytes, sources))),
                    options,
                ],
            )
            .await?;
        Ok(result[0]
            .as_str()
            .context("aria2 did not create a download")?
            .to_owned())
    }
    pub async fn snapshot(&self, gid: &str) -> Result<Value> {
        self.rpc(
            "tellStatus",
            vec![
                json!(gid),
                json!([
                    "status",
                    "completedLength",
                    "downloadSpeed",
                    "connections",
                    "errorCode",
                    "errorMessage",
                    "pieceLength",
                    "numPieces",
                    "bitfield"
                ]),
            ],
        )
        .await
    }
    pub async fn discard(&self, gid: &str) -> Result<()> {
        let snapshot = self.snapshot(gid).await?;
        if matches!(
            snapshot["status"].as_str(),
            Some("active" | "waiting" | "paused")
        ) {
            self.rpc("forceRemove", vec![json!(gid)]).await?;
            for _ in 0..100 {
                if matches!(
                    self.snapshot(gid).await?["status"].as_str(),
                    Some("removed" | "error" | "complete")
                ) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            ensure!(
                matches!(
                    self.snapshot(gid).await?["status"].as_str(),
                    Some("removed" | "error" | "complete")
                ),
                "aria2 did not confirm stopping the writer"
            );
        }
        self.rpc("removeDownloadResult", vec![json!(gid)]).await?;
        Ok(())
    }
    pub fn pid(&self) -> Option<u32> {
        self.child.id()
    }
    /// Replaces a crashed or unresponsive aria2 process. The old process is
    /// killed and reaped first, so no previous writer can touch partial data.
    /// Downloads must be added again; aria2 resumes them from their control files.
    pub async fn restart(&mut self) -> Result<()> {
        let _ = self.child.start_kill();
        tokio::time::timeout(Duration::from_secs(10), self.child.wait())
            .await
            .context("The previous aria2 process did not stop")??;
        *self = match &self.runtime {
            Some(runtime) => Self::launch_guarded(&self.executable, runtime).await?,
            None => Self::launch(&self.executable).await?,
        };
        Ok(())
    }
    pub async fn shutdown(&mut self) {
        let _ = self.rpc("shutdown", vec![]).await;
        if tokio::time::timeout(Duration::from_secs(15), self.child.wait())
            .await
            .is_err()
        {
            let _ = self.child.kill().await;
        }
    }
}
