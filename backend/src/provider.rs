use crate::model::RemoteFile;
use anyhow::{Context, Result, bail, ensure};
use reqwest::{Client, redirect::Policy};
use serde_json::Value;
use std::time::Duration;
use tokio_util::sync::CancellationToken;
use url::Url;

pub fn public_id(link: &str) -> Result<String> {
    let url = Url::parse(link.trim()).context("Enter a public Mail.ru Cloud link")?;
    ensure!(
        matches!(url.scheme(), "http" | "https")
            && url.host_str() == Some("cloud.mail.ru")
            && url.username().is_empty()
            && url.password().is_none()
            && url.port().is_none(),
        "Enter a public Mail.ru Cloud link"
    );
    let parts: Vec<_> = url.path().trim_end_matches('/').split('/').collect();
    ensure!(
        parts.len() == 4
            && parts[0].is_empty()
            && parts[1] == "public"
            && parts[2..].iter().all(|s| !s.is_empty()
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')),
        "Enter a link to a single public file"
    );
    Ok(parts[2..].join("/"))
}

pub fn validate_name(name: &str) -> Result<()> {
    ensure!(
        !name.is_empty()
            && name != "."
            && name != ".."
            && name.len() <= 240
            && !name
                .chars()
                .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':')),
        "The source returned an unsafe file name"
    );
    Ok(())
}

#[derive(Clone)]
pub struct Provider {
    client: Client,
    range_client: Client,
    root: String,
    loopback_sources: bool,
}

fn loopback_url(url: &Url) -> bool {
    url.scheme() == "http"
        && url.username().is_empty()
        && url.password().is_none()
        && match url.host() {
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            _ => false,
        }
}

fn allowed_download_url(url: &Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.host_str().is_some_and(|host| {
            host.ends_with(".cloud.mail.ru") || host.ends_with(".datacloudmail.ru")
        })
}

impl Provider {
    pub fn new() -> Result<Self> {
        Self::with_root("https://cloud.mail.ru/api/v2")
    }
    pub fn with_root(root: &str) -> Result<Self> {
        Ok(Self {
            client: Client::builder()
                .user_agent("Mozilla/5.0 (compatible; CloudMailDownloader/2.0)")
                .timeout(Duration::from_secs(30))
                .redirect(Policy::none())
                .build()?,
            range_client: Client::builder()
                .user_agent("Mozilla/5.0 (compatible; CloudMailDownloader/2.0)")
                .timeout(Duration::from_secs(10))
                .redirect(Policy::custom(|attempt| {
                    if attempt.previous().len() > 3 || !allowed_download_url(attempt.url()) {
                        attempt.error("Unsupported recovery redirect")
                    } else {
                        attempt.follow()
                    }
                }))
                .build()?,
            root: root.into(),
            loopback_sources: false,
        })
    }
    /// Development builds only: use a loopback mock of the Mail.ru API that
    /// also serves the file data.
    #[cfg(debug_assertions)]
    pub fn with_loopback_mock(root: &str) -> Result<Self> {
        ensure!(
            loopback_url(&Url::parse(root)?),
            "The mock Mail.ru API must use http on a loopback address"
        );
        Ok(Self {
            loopback_sources: true,
            ..Self::with_root(root)?
        })
    }
    async fn get(&self, endpoint: &str, params: &[(&str, &str)]) -> Result<Value> {
        let mut response = self
            .client
            .get(format!("{}/{endpoint}", self.root))
            .query(params)
            .header("Accept", "application/json")
            .send()
            .await?
            .error_for_status()?;
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            ensure!(
                bytes.len() + chunk.len() <= 4 * 1024 * 1024,
                "Mail.ru returned oversized metadata"
            );
            bytes.extend_from_slice(&chunk);
        }
        let value: Value = serde_json::from_slice(&bytes)
            .context("Mail.ru returned a challenge page or invalid metadata; retry later")?;
        ensure!(
            value["status"].as_u64() == Some(200),
            "Mail.ru API returned status {}",
            value["status"]
        );
        Ok(value)
    }
    pub async fn resolve(&self, link: &str) -> Result<RemoteFile> {
        let id = public_id(link)?;
        let value = self
            .get(
                "folder",
                &[
                    ("weblink", &id),
                    ("offset", "0"),
                    ("limit", "500"),
                    ("api", "2"),
                ],
            )
            .await?;
        parse_metadata(&value, &id)
    }
    pub async fn sources(&self, file: &RemoteFile) -> Result<Vec<String>> {
        let stamp = crate::model::now().to_string();
        let mut sources = Vec::new();
        for _ in 0..4 {
            let value = self
                .get(
                    "dispatcher",
                    &[("api", "2"), ("email", "anonym"), ("_", &stamp)],
                )
                .await?;
            let raw = value["body"]["weblink_get"][0]["url"]
                .as_str()
                .context("Mail.ru did not provide a download server")?;
            let mut url = Url::parse(raw)?;
            ensure!(
                allowed_download_url(&url) || (self.loopback_sources && loopback_url(&url)),
                "Mail.ru returned an unsupported download server"
            );
            url.set_path(&format!(
                "{}/{}",
                url.path().trim_end_matches('/'),
                file.public_id
            ));
            if !sources.iter().any(|s: &String| {
                Url::parse(s)
                    .ok()
                    .and_then(|u| u.host_str().map(str::to_owned))
                    == url.host_str().map(str::to_owned)
            }) {
                sources.push(url.to_string());
            }
            if sources.len() == 2 {
                break;
            }
        }
        ensure!(!sources.is_empty(), "No download servers available");
        Ok(sources)
    }
    pub(crate) async fn read_range(
        &self,
        source: &str,
        start: u64,
        length: usize,
        size: u64,
        cancel: &CancellationToken,
    ) -> Result<Vec<u8>> {
        use reqwest::{StatusCode, header};
        ensure!(
            length > 0 && start < size && length as u64 <= size - start,
            "Invalid repair range"
        );
        let end = start + length as u64 - 1;
        let request = async {
            let mut response = self
                .range_client
                .get(source)
                .timeout(Duration::from_secs(10))
                .header(header::RANGE, format!("bytes={start}-{end}"))
                .header(header::ACCEPT_ENCODING, "identity")
                .header(header::CACHE_CONTROL, "no-cache")
                .send()
                .await
                .map_err(reqwest::Error::without_url)?;
            ensure!(
                response.status() == StatusCode::PARTIAL_CONTENT,
                "Source did not honor the repair range (HTTP {})",
                response.status()
            );
            let expected = format!("bytes {start}-{end}/{size}");
            ensure!(
                response
                    .headers()
                    .get(header::CONTENT_RANGE)
                    .and_then(|v| v.to_str().ok())
                    == Some(expected.as_str()),
                "Source returned a different repair range"
            );
            ensure!(
                response
                    .headers()
                    .get(header::CONTENT_ENCODING)
                    .is_none_or(|v| v == "identity"),
                "Source encoded the repair range"
            );
            if let Some(value) = response.headers().get(header::CONTENT_LENGTH) {
                ensure!(
                    value.to_str()?.parse::<u64>()? == length as u64,
                    "Source returned a different repair length"
                );
            }
            let mut data = Vec::with_capacity(length);
            while let Some(chunk) = response
                .chunk()
                .await
                .map_err(reqwest::Error::without_url)?
            {
                ensure!(
                    chunk.len() <= length - data.len(),
                    "Source returned an oversized repair range"
                );
                data.extend_from_slice(&chunk);
            }
            ensure!(data.len() == length, "Source truncated the repair range");
            Ok(data)
        };
        tokio::select! {
            _ = cancel.cancelled() => bail!("Recovery paused"),
            result = request => result,
        }
    }
}

pub fn parse_metadata(value: &Value, id: &str) -> Result<RemoteFile> {
    let container = &value["body"];
    let file = if container["kind"] == "file" {
        container
    } else if container["kind"] == "storage" {
        let list = container["list"]
            .as_array()
            .context("Invalid public file metadata")?;
        ensure!(
            list.len() == 1 && list[0]["kind"] == "file" && list[0]["weblink"] == id,
            "Shared folders are not supported; use a single-file link"
        );
        &list[0]
    } else {
        bail!("Shared folders are not supported; use a single-file link")
    };
    let name = file["name"].as_str().context("Missing file name")?;
    validate_name(name)?;
    let size = file["size"].as_u64().context("Invalid file size")?;
    ensure!(
        size <= 9_007_199_254_740_991,
        "File is too large for the WebUI"
    );
    let checksum = file["hash"].as_str().context("Missing Mail.ru checksum")?;
    ensure!(
        checksum.len() == 40 && checksum.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid Mail.ru checksum"
    );
    let extension = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    let kind = match extension.as_str() {
        "zip" | "gz" | "xz" | "tar" | "rar" | "7z" | "dmg" | "pkg" => "archive",
        "mp4" | "mkv" | "mov" | "webm" => "video",
        _ => "document",
    };
    Ok(RemoteFile {
        public_id: id.into(),
        name: name.into(),
        total_bytes: size,
        checksum: checksum.to_ascii_uppercase(),
        kind: kind.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recovery_redirects_require_trusted_https_servers() {
        for url in [
            "https://cloclo1.cloud.mail.ru/file",
            "https://node.datacloudmail.ru/file",
        ] {
            assert!(allowed_download_url(&Url::parse(url).unwrap()));
        }
        for url in [
            "http://cloclo1.cloud.mail.ru/file",
            "https://cloud.mail.ru.evil.test/file",
            "https://127.0.0.1/file",
            "https://user:pass@cloclo1.cloud.mail.ru/file",
            "https://cloclo1.cloud.mail.ru:8443/file",
        ] {
            assert!(!allowed_download_url(&Url::parse(url).unwrap()), "{url}");
        }
    }
    #[test]
    fn mock_sources_must_be_plain_http_on_loopback() {
        for url in ["http://127.0.0.1:3041/get", "http://[::1]:3041/get"] {
            assert!(loopback_url(&Url::parse(url).unwrap()), "{url}");
        }
        for url in [
            "https://127.0.0.1:3041/get",
            "http://localhost:3041/get",
            "http://192.168.1.2:3041/get",
            "http://user@127.0.0.1:3041/get",
        ] {
            assert!(!loopback_url(&Url::parse(url).unwrap()), "{url}");
        }
    }
    #[test]
    fn reject_invalid_links_and_names() {
        for link in [
            "file:///etc/passwd",
            "https://evil.test/public/a/b",
            "https://cloud.mail.ru@evil.test/public/a/b",
            "https://cloud.mail.ru/public/a/b/other",
            "https://cloud.mail.ru/public/a/%2e%2e",
        ] {
            assert!(public_id(link).is_err(), "{link}");
        }
        assert_eq!(
            public_id(" https://cloud.mail.ru/public/example/file/?x=1 ").unwrap(),
            "example/file"
        );
        for name in ["..", "../other", "a/b", "a\\b", "x\0y", "a:b"] {
            assert!(validate_name(name).is_err());
        }
    }
    #[test]
    fn synthetic_storage_matches_exact_file() {
        let mut value = serde_json::json!({"body":{"kind":"storage","list":[{"kind":"file","weblink":"a/b","name":"test.bin","size":21,"hash":"17EA5D5D2C6EF923CA45E14E5F226F80384C86B2"}]}});
        assert!(parse_metadata(&value, "a/b").is_ok());
        assert!(parse_metadata(&value, "a/c").is_err());
        value["body"]["kind"] = "folder".into();
        assert!(parse_metadata(&value, "a/b").is_err());
    }
}
