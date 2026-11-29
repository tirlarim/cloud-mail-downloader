use anyhow::Result;
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use cloud_mail_downloader::{
    api::{self, AppState},
    engine::Engine,
    provider::Provider,
    service::{Command, Service},
    store::Store,
};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc};
use tower::ServiceExt;

#[tokio::test]
async fn settings_api_persists_updates_and_enforces_the_startup_override() -> Result<()> {
    let root = tempfile::tempdir()?;
    let folder = tempfile::Builder::new()
        .prefix(".cloudmail-settings-test-")
        .tempdir_in(dirs::home_dir().expect("The service requires a home directory"))?;
    let directory = folder.path().canonicalize()?;
    let database = root.path().join("jobs.sqlite");
    let executable =
        PathBuf::from(std::env::var("CLOUDMAIL_ARIA2").unwrap_or_else(|_| "aria2c".into()));
    Store::open(&database).await?;
    let pool = sqlx::SqlitePool::connect_with(
        sqlx::sqlite::SqliteConnectOptions::new().filename(&database),
    )
    .await?;
    sqlx::query("INSERT INTO settings(id, data) VALUES(1, ?)")
        .bind(json!({"connectionsPerFile":8, "chartPeriod":"1m"}).to_string())
        .execute(&pool)
        .await?;
    pool.close().await;
    let start = async |limit| {
        let provider = Provider::new()?;
        let (service, worker) = Service::start(
            Store::open(&database).await?,
            Engine::launch(&executable).await?,
            provider.clone(),
            limit,
        )
        .await?;
        let app = api::router(
            AppState {
                service: service.clone(),
                provider,
                hosts: Arc::new(vec!["localhost:3040".into()]),
                finder_enabled: false,
            },
            root.path().join("web"),
        );
        Ok::<_, anyhow::Error>((service, worker, app))
    };

    async fn request(
        app: &axum::Router,
        body: Option<Value>,
        expected: StatusCode,
    ) -> Result<Value> {
        let method = if body.is_some() { "PATCH" } else { "GET" };
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri("/api/settings")
                    .header("host", "localhost:3040")
                    .header("content-type", "application/json")
                    .body(body.map_or_else(Body::empty, |body| Body::from(body.to_string())))?,
            )
            .await?;
        assert_eq!(response.status(), expected);
        let raw = axum::body::to_bytes(response.into_body(), 32 * 1024).await?;
        Ok(serde_json::from_slice(&raw)?)
    }

    let (service, worker, app) = start(None).await?;
    let defaults = request(&app, None, StatusCode::OK).await?;
    assert_eq!(
        defaults,
        json!({
            "defaultDirectory":null, "maxActive":3, "maxActiveOverridden":false,
            "connectionsPerFile":8, "theme":null, "language":"system",
            "chartPeriod":"1m", "pauseChartWhenIdle":true
        })
    );

    for body in [
        json!({"maxActive":5, "connectionsPerFile":17}),
        json!({"maxActive":0}),
        json!({"chartPeriod":"realtime"}),
        json!({"defaultDirectory":directory.join("unavailable")}),
    ] {
        assert!(request(&app, Some(body), StatusCode::BAD_REQUEST).await?["error"].is_string());
    }
    assert_eq!(request(&app, None, StatusCode::OK).await?, defaults);

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri("/api/settings")
                .header("host", "localhost:3040")
                .body(Body::from("{}"))?,
        )
        .await?;
    assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);

    request(
        &app,
        Some(json!({
            "defaultDirectory":directory, "maxActive":6, "connectionsPerFile":2,
            "theme":"dark", "language":"ru"
        })),
        StatusCode::OK,
    )
    .await?;
    let saved = request(
        &app,
        Some(json!({"chartPeriod":"6h", "pauseChartWhenIdle":false})),
        StatusCode::OK,
    )
    .await?;
    assert_eq!(
        saved,
        json!({
            "defaultDirectory":directory, "maxActive":6, "maxActiveOverridden":false,
            "connectionsPerFile":2, "theme":"dark", "language":"ru",
            "chartPeriod":"6h", "pauseChartWhenIdle":false
        })
    );
    let unlimited = request(&app, Some(json!({"maxActive":null})), StatusCode::OK).await?;
    assert!(unlimited["maxActive"].is_null());
    service.command(Command::Shutdown).await?;
    worker.await??;

    let (service, worker, app) = start(Some(4)).await?;
    let settings = request(&app, None, StatusCode::OK).await?;
    assert_eq!(settings["maxActive"], 4);
    assert_eq!(settings["maxActiveOverridden"], true);
    assert_eq!(settings["language"], "ru");
    for limit in [json!(7), Value::Null] {
        let rejected = request(
            &app,
            Some(json!({"maxActive":limit})),
            StatusCode::BAD_REQUEST,
        )
        .await?;
        assert!(
            rejected["error"]
                .as_str()
                .unwrap()
                .contains("CLOUDMAIL_CONCURRENT_DOWNLOADS")
        );
    }
    let cleared = request(
        &app,
        Some(json!({"defaultDirectory":null, "language":"system"})),
        StatusCode::OK,
    )
    .await?;
    assert!(cleared["defaultDirectory"].is_null());
    assert_eq!(cleared["language"], "system");
    service.command(Command::Shutdown).await?;
    worker.await??;

    let (service, worker, app) = start(None).await?;
    let mut expected = unlimited;
    expected["defaultDirectory"] = Value::Null;
    expected["language"] = json!("system");
    assert_eq!(request(&app, None, StatusCode::OK).await?, expected);
    service.command(Command::Shutdown).await?;
    worker.await??;
    Ok(())
}

#[tokio::test]
async fn api_guards_and_queue_recovery() -> Result<()> {
    let root = tempfile::tempdir()?.keep();
    let store = Store::open(&root.join("jobs #1?.sqlite")).await?;
    let value = serde_json::json!({"id":"recovered", "publicId":"a/b", "name":"fixture.bin", "kind":"document", "totalBytes":21, "checksum":"17EA5D5D2C6EF923CA45E14E5F226F80384C86B2", "status":"downloading", "downloadedBytes":10, "sessionBytes":10, "bytesPerSecond":50, "activeSeconds":1, "pieceBytes":1048576, "completedPieces":0, "parallelConnections":4, "maxConnections":8, "addedAt":0, "downloadedAt":null, "verifiedAt":null, "verificationProgress":0, "failure":null, "error":null, "savePath":root.join("fixture.bin"), "saveDirectory":root, "comment":"original", "attempts":0, "retryAt":null});
    store.save(&serde_json::from_value(value)?).await?;
    let engine = Engine::launch(&PathBuf::from(
        std::env::var("CLOUDMAIL_ARIA2").unwrap_or_else(|_| "aria2c".into()),
    ))
    .await?;
    let provider = Provider::new()?;
    let (service, worker) =
        Service::start(store.clone(), engine, provider.clone(), Some(2)).await?;
    let recovered = service.jobs.read().await[0].clone();
    assert_eq!(
        recovered.status,
        cloud_mail_downloader::model::Status::Paused
    );
    assert_eq!(recovered.downloaded_bytes, 10);
    assert_eq!(recovered.bytes_per_second, 0);
    assert_eq!(recovered.parallel_connections, 0);
    let app = api::router(
        AppState {
            service: service.clone(),
            provider,
            hosts: Arc::new(vec!["localhost:3040".into()]),
            finder_enabled: true,
        },
        root.join("web"),
    );
    for (host, origin, method, path, content_type, expected) in [
        (
            "localhost:3040",
            None,
            "GET",
            "/api/health",
            None,
            StatusCode::OK,
        ),
        (
            "evil.test",
            None,
            "GET",
            "/api/downloads",
            None,
            StatusCode::FORBIDDEN,
        ),
        (
            "localhost:3040",
            Some("https://evil.test"),
            "GET",
            "/api/destinations/volumes",
            None,
            StatusCode::FORBIDDEN,
        ),
        (
            "localhost:3040",
            None,
            "POST",
            "/api/links/inspect",
            Some("text/plain"),
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
        ),
        (
            "localhost:3040",
            None,
            "GET",
            "/api/no-such-route",
            None,
            StatusCode::NOT_FOUND,
        ),
        (
            "localhost:3040",
            None,
            "GET",
            "/api/speed?period=invalid",
            None,
            StatusCode::BAD_REQUEST,
        ),
        (
            "localhost:3040",
            None,
            "GET",
            "/api/speed?period=24h&maxPoints=64",
            None,
            StatusCode::OK,
        ),
        (
            "localhost:3040",
            None,
            "POST",
            "/api/downloads/recovered/actions",
            Some("application/json"),
            StatusCode::BAD_REQUEST,
        ),
    ] {
        let mut request = Request::builder()
            .method(method)
            .uri(path)
            .header("host", host);
        if let Some(origin) = origin {
            request = request.header("origin", origin);
        }
        if let Some(content_type) = content_type {
            request = request.header("content-type", content_type);
        }
        let response = app
            .clone()
            .oneshot(request.body(Body::from("{\"action\":\"unknown\"}"))?)
            .await?;
        assert_eq!(response.status(), expected, "{method} {path}");
    }
    for period in ["1m", "5m", "30m", "3h", "6h", "12h", "24h"] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/speed?period={period}&maxPoints=0"))
                    .header("host", "localhost:3040")
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), 1_000_000).await?;
        let snapshot: serde_json::Value = serde_json::from_slice(&body)?;
        assert_eq!(snapshot["active"], false);
        assert!(snapshot["origin"].is_u64());
        assert!(snapshot["end"].is_u64());
        assert!(snapshot["cursor"].is_u64());
        assert!(snapshot["points"].as_array().unwrap().len() <= 67);
    }
    for (local, forwarded, expected) in [
        (false, false, false),
        (true, false, true),
        (true, true, false),
    ] {
        let mut request = Request::builder()
            .uri("/api/downloads")
            .header("host", "localhost:3040");
        if local {
            request = request.extension(axum::extract::ConnectInfo(
                "127.0.0.1:12345".parse::<std::net::SocketAddr>()?,
            ));
        }
        if forwarded {
            request = request.header("x-forwarded-for", "192.0.2.1");
        }
        let response = app.clone().oneshot(request.body(Body::empty())?).await?;
        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), 1_000_000).await?;
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&body)?["finderAvailable"],
            expected
        );
    }
    // Reject remote access, unknown IDs and arbitrary paths without launching Finder.
    for (id, local, body, expected, message) in [
        (
            "recovered",
            false,
            r#"{"target":"file"}"#,
            StatusCode::BAD_REQUEST,
            Some("direct local connection"),
        ),
        (
            "unknown",
            true,
            r#"{"target":"file"}"#,
            StatusCode::BAD_REQUEST,
            Some("Download not found"),
        ),
        (
            "recovered",
            true,
            r#"{"target":"file","path":"/different/file"}"#,
            StatusCode::UNPROCESSABLE_ENTITY,
            None,
        ),
        (
            "recovered",
            true,
            r#"{"target":"invalid"}"#,
            StatusCode::UNPROCESSABLE_ENTITY,
            None,
        ),
    ] {
        let mut request = Request::builder()
            .method("POST")
            .uri(format!("/api/downloads/{id}/reveal"))
            .header("host", "localhost:3040")
            .header("content-type", "application/json");
        if local {
            request = request.extension(axum::extract::ConnectInfo(
                "127.0.0.1:12345".parse::<std::net::SocketAddr>()?,
            ));
        }
        let response = app.clone().oneshot(request.body(Body::from(body))?).await?;
        assert_eq!(response.status(), expected);
        if let Some(message) = message {
            let body = axum::body::to_bytes(response.into_body(), 1_000_000).await?;
            assert!(String::from_utf8_lossy(&body).contains(message));
        }
    }
    service
        .command(Command::Comment(
            "recovered".into(),
            "persisted comment".into(),
        ))
        .await?;
    service.command(Command::Shutdown).await?;
    worker.await??;
    assert_eq!(store.load().await?[0].comment, "persisted comment");
    assert_eq!(
        store.load().await?[0].status,
        cloud_mail_downloader::model::Status::Paused
    );
    std::fs::remove_dir_all(&root)?;
    Ok(())
}
