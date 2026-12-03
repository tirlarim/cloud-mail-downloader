use anyhow::{Context, Result, ensure};
use cloud_mail_downloader::{
    api::{self, AppState},
    engine::Engine,
    provider::Provider,
    service::{Command, Service},
    settings::validate_max_active,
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
    let parent_pid = std::env::var("CLOUDMAIL_PARENT_PID")
        .ok()
        .map(|value| value.parse::<libc::pid_t>())
        .transpose()
        .context("CLOUDMAIL_PARENT_PID must be a positive process ID")?;
    if let Some(parent_pid) = parent_pid {
        ensure!(parent_pid > 0, "CLOUDMAIL_PARENT_PID must be positive");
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
    let provider = provider()?;
    let concurrency = match std::env::var("CLOUDMAIL_CONCURRENT_DOWNLOADS") {
        Ok(value) => {
            let limit = value.parse::<usize>()?;
            validate_max_active(limit)?;
            Some(limit)
        }
        Err(std::env::VarError::NotPresent) => None,
        Err(error) => return Err(error.into()),
    };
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
            finder_enabled: cfg!(target_os = "macos")
                && std::env::var("CLOUDMAIL_FINDER").as_deref() != Ok("0"),
        },
        web,
    );
    let listener = tokio::net::TcpListener::bind(bind).await?;
    tracing::info!(%bind,"Cloud Mail Downloader started");
    let stop = tokio_util::sync::CancellationToken::new();
    let stop_server = stop.clone();
    let mut server = tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .with_graceful_shutdown(stop_server.cancelled_owned())
        .await
    });
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let parent_closed = async {
        if let Some(parent_pid) = parent_pid {
            while unsafe { libc::getppid() } == parent_pid {
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            }
        } else {
            std::future::pending::<()>().await;
        }
    };
    tokio::select! {
        result=&mut coordinator=>{result??;anyhow::bail!("Download coordinator stopped unexpectedly");}
        result=&mut server=>{result??;}
        _=tokio::signal::ctrl_c()=>{}
        _=terminate.recv()=>{}
        _=parent_closed=>{tracing::info!("Application closed; stopping download manager");}
    }
    stop.cancel();
    service.command(Command::Shutdown).await?;
    coordinator.await??;
    if !server.is_finished() {
        server.await??;
    }
    Ok(())
}

#[cfg(debug_assertions)]
fn provider() -> Result<Provider> {
    match std::env::var("CLOUDMAIL_MOCK_API") {
        Ok(root) => {
            tracing::warn!(%root, "Using the mock Mail.ru API");
            Provider::with_loopback_mock(&root)
        }
        Err(_) => Provider::new(),
    }
}

#[cfg(not(debug_assertions))]
fn provider() -> Result<Provider> {
    Provider::new()
}
