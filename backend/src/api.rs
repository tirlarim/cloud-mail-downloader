use crate::{
    files, finder,
    model::RemoteFile,
    provider::Provider,
    service::{Add, Command, Service},
    settings::{Settings, SettingsUpdate},
};
use anyhow::{Context, Result, ensure};
use axum::{
    Extension, Json, Router,
    extract::{ConnectInfo, DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{net::SocketAddr, path::PathBuf, sync::Arc};
use tower_http::{
    services::{ServeDir, ServeFile},
    trace::TraceLayer,
};

#[derive(Clone)]
pub struct AppState {
    pub service: Service,
    pub provider: Provider,
    pub hosts: Arc<Vec<String>>,
    pub finder_enabled: bool,
}
struct Error(anyhow::Error);
impl<E: Into<anyhow::Error>> From<E> for Error {
    fn from(e: E) -> Self {
        Self(e.into())
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        (
            StatusCode::BAD_REQUEST,
            Json(json!({"error":self.0.to_string()})),
        )
            .into_response()
    }
}
type ApiResult<T> = std::result::Result<Json<T>, Error>;
pub fn router(state: AppState, web: PathBuf) -> Router {
    Router::new()
        .route(
            "/api/health",
            get(|| async { Json(json!({"status":"ok","version":env!("CLOUDMAIL_VERSION")})) }),
        )
        .route("/api/downloads", get(list).post(add))
        .route("/api/settings", get(settings).patch(update_settings))
        .route("/api/downloads/{id}", axum::routing::delete(remove))
        .route("/api/downloads/{id}/actions", post(action))
        .route("/api/downloads/{id}/reveal", post(reveal))
        .route("/api/downloads/{id}/comment", axum::routing::put(comment))
        .route("/api/links/inspect", post(inspect))
        .route("/api/destinations/volumes", get(volumes))
        .route("/api/destinations/browse", get(browse))
        .route("/api/destinations/check", post(check))
        .route("/api/speed", get(speed))
        .route("/api/speed/files", post(file_speed))
        .route(
            "/api/{*path}",
            get(|| async {
                (
                    StatusCode::NOT_FOUND,
                    Json(json!({"error":"Unknown API route"})),
                )
            }),
        )
        .fallback_service(
            ServeDir::new(&web).not_found_service(ServeFile::new(web.join("index.html"))),
        )
        .layer(DefaultBodyLimit::max(32 * 1024))
        .layer(middleware::from_fn_with_state(state.clone(), guard))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
async fn guard(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !state.hosts.iter().any(|h| h == host) {
        return (StatusCode::FORBIDDEN, "Unknown host").into_response();
    }
    if let Some(origin) = request.headers().get(header::ORIGIN) {
        let valid = origin
            .to_str()
            .ok()
            .and_then(|s| url::Url::parse(s).ok())
            .is_some_and(|u| {
                let authority = match u.port() {
                    Some(p) => format!("{}:{p}", u.host_str().unwrap_or("")),
                    None => u.host_str().unwrap_or("").into(),
                };
                matches!(u.scheme(), "http" | "https")
                    && (state.hosts.contains(&authority)
                        || ["http://localhost:5173/", "http://127.0.0.1:5173/"]
                            .contains(&u.as_str()))
            });
        if !valid {
            return (
                StatusCode::FORBIDDEN,
                "Cross-origin requests are not allowed",
            )
                .into_response();
        }
    }
    if request.uri().path().starts_with("/api/")
        && matches!(
            *request.method(),
            axum::http::Method::POST
                | axum::http::Method::PUT
                | axum::http::Method::PATCH
                | axum::http::Method::DELETE
        )
        && !request
            .headers()
            .get(header::CONTENT_TYPE)
            .is_some_and(|v| {
                v.to_str()
                    .is_ok_and(|s| s.split(';').next() == Some("application/json"))
            })
    {
        return (StatusCode::UNSUPPORTED_MEDIA_TYPE, "Use application/json").into_response();
    }
    let mut response = next.run(request).await;
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        header::HeaderValue::from_static("nosniff"),
    );
    response
}
fn loopback_host(host: &str) -> bool {
    host == "localhost"
        || host
            .trim_matches(['[', ']'])
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}
fn finder_available(enabled: bool, headers: &HeaderMap, peer: Option<SocketAddr>) -> bool {
    enabled
        && peer.is_some_and(|peer| peer.ip().is_loopback())
        && headers
            .get(header::HOST)
            .and_then(|host| host.to_str().ok())
            .and_then(|host| host.parse::<axum::http::uri::Authority>().ok())
            .is_some_and(|host| loopback_host(host.host()))
        && [
            "forwarded",
            "x-forwarded-for",
            "x-forwarded-host",
            "x-real-ip",
        ]
        .iter()
        .all(|header| !headers.contains_key(*header))
        && headers.get(header::ORIGIN).is_none_or(|origin| {
            origin
                .to_str()
                .ok()
                .and_then(|origin| url::Url::parse(origin).ok())
                .is_some_and(|origin| origin.host_str().is_some_and(loopback_host))
        })
}
async fn list(
    State(s): State<AppState>,
    headers: HeaderMap,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
) -> Json<Value> {
    let available = finder_available(
        s.finder_enabled,
        &headers,
        peer.map(|Extension(ConnectInfo(peer))| peer),
    );
    Json(json!({"downloads":*s.service.jobs.read().await, "finderAvailable":available}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reveal {
    target: finder::Target,
}
async fn reveal(
    State(s): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    Json(request): Json<Reveal>,
) -> ApiResult<Value> {
    ensure_api(
        finder_available(
            s.finder_enabled,
            &headers,
            peer.map(|Extension(ConnectInfo(peer))| peer),
        ),
        "Finder is only available for a direct local connection",
    )?;
    let job = s
        .service
        .jobs
        .read()
        .await
        .iter()
        .find(|job| job.id == id)
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("Download not found"))?;
    finder::reveal(
        job.save_path.into(),
        job.save_directory.into(),
        request.target,
    )
    .await?;
    Ok(Json(json!({"ok":true})))
}
async fn add(State(s): State<AppState>, Json(add): Json<Add>) -> ApiResult<Value> {
    allowed(&add.directory)?;
    s.service.command(Command::Add(add)).await?;
    Ok(Json(json!({"ok":true})))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SettingsResponse {
    #[serde(flatten)]
    values: Settings,
    max_active_overridden: bool,
}

async fn settings(State(s): State<AppState>) -> Json<SettingsResponse> {
    let (mut values, limit) = s.service.settings().await;
    if let Some(limit) = limit {
        values.max_active = Some(limit);
    }
    Json(SettingsResponse {
        values,
        max_active_overridden: limit.is_some(),
    })
}

async fn update_settings(
    State(s): State<AppState>,
    Json(mut update): Json<SettingsUpdate>,
) -> ApiResult<SettingsResponse> {
    if let Some(Some(directory)) = &mut update.default_directory {
        let (path, _) = allowed(directory)?;
        files::ensure_writable(&path)?;
        *directory = path.to_str().context("Invalid folder path")?.to_owned();
    }
    s.service.command(Command::UpdateSettings(update)).await?;
    Ok(settings(State(s)).await)
}
#[derive(Deserialize)]
struct Link {
    link: String,
}
async fn inspect(State(s): State<AppState>, Json(link): Json<Link>) -> ApiResult<RemoteFile> {
    Ok(Json(s.provider.resolve(&link.link).await?))
}
#[derive(Deserialize)]
struct Action {
    action: String,
}
async fn action(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(a): Json<Action>,
) -> ApiResult<Value> {
    s.service.command(Command::Action(id, a.action)).await?;
    Ok(Json(json!({"ok":true})))
}
#[derive(Deserialize)]
struct Comment {
    comment: String,
}
async fn comment(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(a): Json<Comment>,
) -> ApiResult<Value> {
    s.service.command(Command::Comment(id, a.comment)).await?;
    Ok(Json(json!({"ok":true})))
}
async fn remove(State(s): State<AppState>, Path(id): Path<String>) -> ApiResult<Value> {
    s.service.command(Command::Remove(id)).await?;
    Ok(Json(json!({"ok":true})))
}

fn roots() -> Vec<PathBuf> {
    let mut roots = vec![dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))];
    if let Ok(entries) = std::fs::read_dir("/Volumes") {
        roots.extend(
            entries
                .flatten()
                .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
                .filter_map(|e| e.path().canonicalize().ok())
                .filter(|p| p.is_dir() && p != std::path::Path::new("/")),
        );
    }
    roots
}
fn allowed(raw: &str) -> Result<(PathBuf, PathBuf)> {
    let path = std::fs::canonicalize(raw).context("The destination folder is unavailable")?;
    let root = roots()
        .into_iter()
        .find(|r| path.starts_with(r))
        .ok_or_else(|| {
            anyhow::anyhow!("Choose a folder in your home directory or a mounted volume")
        })?;
    ensure!(path.is_dir(), "Choose a directory");
    Ok((path, root))
}
fn volume(root: &std::path::Path) -> Result<Value> {
    Ok(
        json!({"id":root,"name":if Some(root.to_path_buf())==dirs::home_dir(){"Home".into()}else{root.file_name().unwrap_or_default().to_string_lossy().into_owned()},"kind":if root.starts_with("/Volumes"){"External"}else{"Internal"},"availableBytes":fs2::available_space(root)?,"rootFolderId":root}),
    )
}
fn folder(path: &std::path::Path, root: &std::path::Path) -> Value {
    use std::os::unix::ffi::OsStrExt;
    let writable = std::ffi::CString::new(path.as_os_str().as_bytes())
        .is_ok_and(|p| unsafe { libc::access(p.as_ptr(), libc::W_OK) == 0 });
    json!({"id":path,"name":path.file_name().unwrap_or_default().to_string_lossy(),"path":path,"volumeId":root,"parentId":if path==root{None}else{path.parent()},"writable":writable})
}
async fn volumes() -> ApiResult<Value> {
    Ok(Json(json!(
        roots()
            .iter()
            .map(|r| volume(r))
            .collect::<Result<Vec<_>>>()?
    )))
}
#[derive(Deserialize)]
struct FolderQuery {
    id: String,
}
async fn browse(Query(q): Query<FolderQuery>) -> ApiResult<Value> {
    let (path, root) = allowed(&q.id)?;
    let mut children = Vec::new();
    for entry in std::fs::read_dir(&path)?.flatten() {
        if children.len() >= 5000 {
            break;
        }
        if entry.file_name().to_string_lossy().starts_with('.') || !entry.file_type()?.is_dir() {
            continue;
        }
        children.push(folder(&entry.path(), &root));
    }
    children.sort_by_key(|f| f["name"].as_str().unwrap_or("").to_ascii_lowercase());
    Ok(Json(
        json!({"folder":folder(&path,&root),"volume":volume(&root)?,"children":children}),
    ))
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Check {
    folder_id: String,
    file: RemoteFile,
}
async fn check(Json(q): Json<Check>) -> ApiResult<Value> {
    let (path, root) = allowed(&q.folder_id)?;
    match files::validate_destination(path.to_str().unwrap_or(""), &q.file) {
        Ok((path, _)) => Ok(Json(
            json!({"destination":{"folder":folder(&path,&root),"volume":volume(&root)?,"savePath":path.join(q.file.name)}}),
        )),
        Err(e) => Ok(Json(json!({"error":e.to_string()}))),
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SpeedQuery {
    period: String,
    since: Option<u64>,
    max_points: Option<usize>,
    #[serde(default)]
    include_idle: bool,
}
async fn speed(State(s): State<AppState>, Query(q): Query<SpeedQuery>) -> ApiResult<Value> {
    let stats = s.service.stats.read().await;
    Ok(Json(json!(
        stats
            .total(
                &q.period,
                q.since,
                q.max_points.unwrap_or(1000),
                q.include_idle
            )
            .ok_or_else(|| anyhow::anyhow!("Unknown speed period"))?
    )))
}
#[derive(Deserialize)]
struct FileSpeed {
    ids: Vec<String>,
    since: Option<u64>,
}
async fn file_speed(State(s): State<AppState>, Json(q): Json<FileSpeed>) -> ApiResult<Value> {
    ensure_api(q.ids.len() <= 200, "Request at most 200 file histories")?;
    Ok(Json(
        json!({"files":s.service.stats.read().await.files(&q.ids,q.since)}),
    ))
}
fn ensure_api(valid: bool, message: &str) -> Result<()> {
    ensure!(valid, "{message}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finder_requires_an_enabled_direct_loopback_connection() {
        let peer = Some("127.0.0.1:12345".parse().unwrap());
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, "localhost:3040".parse().unwrap());
        assert!(finder_available(true, &headers, peer));
        assert!(!finder_available(false, &headers, peer));
        assert!(!finder_available(true, &headers, None));
        assert!(!finder_available(
            true,
            &headers,
            Some("192.0.2.1:12345".parse().unwrap())
        ));
        for name in [
            "forwarded",
            "x-forwarded-for",
            "x-forwarded-host",
            "x-real-ip",
        ] {
            headers.insert(name, "127.0.0.1".parse().unwrap());
            assert!(!finder_available(true, &headers, peer));
            headers.remove(name);
        }
        for host in [
            "downloads.example",
            "cloud-mail.local",
            "localhost.example",
            "192.0.2.1",
        ] {
            headers.insert(header::HOST, host.parse().unwrap());
            assert!(!finder_available(true, &headers, peer));
        }
        for host in ["127.0.0.1:3040", "localhost:3040", "[::1]:3040"] {
            headers.insert(header::HOST, host.parse().unwrap());
            assert!(finder_available(true, &headers, peer));
        }
        headers.insert(header::ORIGIN, "http://localhost:5173".parse().unwrap());
        assert!(finder_available(true, &headers, peer));
        headers.insert(header::ORIGIN, "https://remote.example".parse().unwrap());
        assert!(!finder_available(true, &headers, peer));
    }
}
