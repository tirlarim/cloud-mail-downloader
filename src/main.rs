use anyhow::{Context, Result, ensure};
use cloud_mail_downloader::{
    api::{self, AppState},
    engine::Engine,
    provider::Provider,
    service::{Command, Service},
    store::Store,
};
use fs2::FileExt;
use std::{path::PathBuf, sync::Arc};

#[tokio::main]
async fn main() -> Result<()> {
    if std::env::args().any(|s| s == "--version") {
        println!("cloud-mail-downloader {}", env!("CLOUDMAIL_VERSION"));
        return Ok(());
    }
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "cloud_mail_downloader=info,tower_http=warn".into()),
        )
        .init();
    let bind: std::net::SocketAddr = std::env::var("CLOUDMAIL_BIND")
        .unwrap_or_else(|_| "127.0.0.1:3040".into())
        .parse()?;
    ensure!(
        bind.ip().is_loopback(),
        "CLOUDMAIL_BIND must use a loopback address"
    );
    let data =
        PathBuf::from(std::env::var_os("CLOUDMAIL_DATA_DIR").unwrap_or_else(|| "data".into()));
    std::fs::create_dir_all(&data)?;
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(data.join("service.lock"))?;
    lock.try_lock_exclusive()
        .context("Another download service is already using this data directory")?;
    let executable =
        PathBuf::from(std::env::var_os("CLOUDMAIL_ARIA2").unwrap_or_else(|| "aria2c".into()));
    let engine = Engine::launch_guarded(&executable, &data).await?;
    let provider = Provider::new()?;
    let concurrency = std::env::var("CLOUDMAIL_CONCURRENT_DOWNLOADS")
        .unwrap_or_else(|_| "3".into())
        .parse::<usize>()?;
    ensure!(
        (1..=16).contains(&concurrency),
        "Concurrent downloads must be between 1 and 16"
    );
    let (service, mut coordinator) = Service::start(
        Store::open(&data.join("jobs.sqlite")).await?,
        engine,
        provider.clone(),
        concurrency,
    )
    .await?;
    let web =
        PathBuf::from(std::env::var_os("CLOUDMAIL_WEB_DIR").unwrap_or_else(|| "web-dist".into()));
    let hosts = Arc::new(vec![
        format!("127.0.0.1:{}", bind.port()),
        format!("localhost:{}", bind.port()),
        "cloud-mail.local".into(),
    ]);
    let app = api::router(
        AppState {
            service: service.clone(),
            provider,
            hosts,
        },
        web,
    );
    let listener = tokio::net::TcpListener::bind(bind).await?;
    tracing::info!(%bind,"Cloud Mail Downloader started");
    let stop = tokio_util::sync::CancellationToken::new();
    let stop_server = stop.clone();
    let mut server = tokio::spawn(async move {
        axum::serve(listener, app)
            .with_graceful_shutdown(stop_server.cancelled_owned())
            .await
    });
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    tokio::select! {
        result=&mut coordinator=>{result??;anyhow::bail!("Download coordinator stopped unexpectedly");}
        result=&mut server=>{result??;}
        _=tokio::signal::ctrl_c()=>{}
        _=terminate.recv()=>{}
    }
    stop.cancel();
    service.command(Command::Shutdown).await?;
    coordinator.await??;
    if !server.is_finished() {
        server.await??;
    }
    Ok(())
}
