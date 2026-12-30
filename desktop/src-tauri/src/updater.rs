use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter, Url};
use tauri_plugin_updater::{Update, UpdaterExt};

const DEFAULT_ENDPOINT: &str =
    "https://github.com/vectorxxxx/dynamic-island/releases/latest/download/latest.json";
static INSTALLING: AtomicBool = AtomicBool::new(false);

struct InstallGuard;
impl Drop for InstallGuard {
    fn drop(&mut self) {
        INSTALLING.store(false, Ordering::Release);
    }
}

#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Serialize)]
pub struct AppUpdateMeta {
    version: String,
    endpoint: String,
    configured: bool,
}

#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    available: bool,
    current_version: String,
    version: Option<String>,
    body: Option<String>,
    history: Vec<String>,
    date: Option<String>,
    endpoint: String,
}

#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "UpdateProgressEvent"))]
#[derive(Clone, Serialize)]
pub(crate) struct Progress<'a> {
    #[cfg_attr(test, ts(type = "number"))]
    downloaded: u64,
    #[cfg_attr(test, ts(type = "number | null"))]
    total: Option<u64>,
    version: &'a str,
}

fn parse_endpoint(input: Option<&str>) -> Result<Url, String> {
    let value = input
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_ENDPOINT);
    let invalid = "更新地址必须是包含主机名的 HTTPS URL";
    // URL parsers can normalize https:///path into a host.
    if !value
        .get(..8)
        .is_some_and(|s| s.eq_ignore_ascii_case("https://"))
        || value[8..].starts_with(['/', '\\', '?', '#'])
        || value.chars().any(char::is_control)
    {
        return Err(invalid.into());
    }
    let url = Url::parse(value).map_err(|_| invalid)?;
    if url.scheme() != "https" || !url.has_host() {
        return Err(invalid.into());
    }
    Ok(url)
}

#[tauri::command]
pub async fn get_app_update_meta() -> AppUpdateMeta {
    let config: serde_json::Value =
        serde_json::from_str(include_str!("../tauri.conf.json")).expect("invalid tauri.conf.json");
    AppUpdateMeta {
        version: env!("CARGO_PKG_VERSION").into(),
        endpoint: DEFAULT_ENDPOINT.into(),
        configured: config["plugins"]["updater"]["pubkey"]
            .as_str()
            .is_some_and(|s| !s.trim().is_empty()),
    }
}

const CHUNK: usize = 512 * 1024;

fn parse_proxy(raw: &str) -> Option<Url> {
    let field = |scheme: &str| {
        raw.split(';')
            .filter_map(|s| s.split_once('='))
            .find(|(key, _)| key.trim().eq_ignore_ascii_case(scheme))
            .map(|(_, value)| value)
    };
    let value = if raw.contains('=') {
        field("https").or_else(|| field("http"))?
    } else {
        raw
    }
    .trim();
    let address = value
        .split_once("://")
        .map_or(value, |(_, a)| a)
        .trim_end_matches('/');
    if address.contains(['/', '\\', '?', '#', '@', ';'])
        || address.chars().any(char::is_whitespace)
        || address.rsplit_once(':')?.1.parse::<u16>().ok()? == 0
    {
        return None;
    }
    let url = if value.contains("://") {
        Url::parse(value)
    } else {
        Url::parse(&format!("http://{value}"))
    }
    .ok()?;
    (matches!(url.scheme(), "http" | "https") && url.has_host()).then_some(url)
}

fn system_proxy() -> Option<Url> {
    for key in ["HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy"] {
        if let Ok(value) = std::env::var(key) {
            if !value.trim().is_empty() {
                return parse_proxy(&value);
            }
        }
    }
    #[cfg(windows)]
    {
        let settings = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
            .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings")
            .ok()?;
        if settings.get_value::<u32, _>("ProxyEnable").ok()? == 1 {
            return parse_proxy(&settings.get_value::<String, _>("ProxyServer").ok()?);
        }
    }
    None
}

// Half-open ranges internally. HTTP uses an inclusive last byte.
fn ranges(size: usize) -> impl Iterator<Item = std::ops::Range<usize>> {
    (0..size)
        .step_by(CHUNK)
        .map(move |start| start..start.saturating_add(CHUNK).min(size))
}

async fn fetch_part(
    client: &reqwest::Client,
    url: &Url,
    range: std::ops::Range<usize>,
    total: usize,
) -> Option<Vec<u8>> {
    let span = format!("{}-{}", range.start, range.end - 1);
    let mut response = client
        .get(url.clone())
        .header("Range", format!("bytes={span}"))
        .send()
        .await
        .ok()?;
    if response.status() != reqwest::StatusCode::PARTIAL_CONTENT
        || response.headers().get("content-range")?.to_str().ok()?
            != format!("bytes {span}/{total}")
    {
        return None;
    }
    let mut bytes = Vec::with_capacity(range.len());
    while let Some(chunk) = response.chunk().await.ok()? {
        if chunk.len() > range.len() - bytes.len() {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    (bytes.len() == range.len()).then_some(bytes)
}

async fn parallel_download(
    download_url: &Url,
    proxy: Option<&Url>,
    mut progress: impl FnMut(u64, Option<u64>),
) -> Option<Vec<u8>> {
    use futures_util::{stream, StreamExt};
    use std::time::Duration;
    let mut builder = reqwest::Client::builder()
        .https_only(true)
        .user_agent("Dynamic-Island-Updater")
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(30));
    if let Some(proxy) = proxy {
        builder = builder.proxy(reqwest::Proxy::all(proxy.clone()).ok()?);
    }
    let client = builder.build().ok()?;
    let head = client
        .head(download_url.clone())
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    let total = head
        .headers()
        .get("content-length")?
        .to_str()
        .ok()?
        .parse::<usize>()
        .ok()?;
    // Bound allocations based on untrusted response headers.
    if total <= 2 * CHUNK
        || total > 256 * 1024 * 1024
        || !head
            .headers()
            .get("accept-ranges")?
            .to_str()
            .ok()?
            .eq_ignore_ascii_case("bytes")
    {
        return None;
    }
    let url = head.url();
    let client = &client;
    let mut parts = stream::iter(ranges(total))
        .map(|range| async move {
            for _ in 0..3 {
                if let Some(bytes) = fetch_part(client, url, range.clone(), total).await {
                    return Some((range, bytes));
                }
            }
            None
        })
        .buffer_unordered(12);
    let mut data = vec![0; total];
    let mut received = 0;
    while let Some(part) = parts.next().await {
        let (range, bytes) = part?;
        data[range].copy_from_slice(&bytes);
        received += bytes.len();
        progress(received as u64, Some(total as u64));
    }
    (received == total).then_some(data)
}

// Tauri updater 2.12 verifies in download(), NOT install(). Mirror its
// minisign and trusted version checks before handing it external bytes.
fn verify_package(bytes: &[u8], signature: &str, version: &str) -> Result<(), String> {
    use base64::Engine;
    use minisign_verify::{PublicKey, Signature};
    let decode = |s: &str| {
        base64::engine::general_purpose::STANDARD
            .decode(s)
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
            .ok_or("更新签名编码无效")
    };
    let config: serde_json::Value =
        serde_json::from_str(include_str!("../tauri.conf.json")).map_err(|e| e.to_string())?;
    let updater = &config["plugins"]["updater"];
    let key = PublicKey::decode(&decode(updater["pubkey"].as_str().ok_or("缺少更新公钥")?)?)
        .map_err(|e| e.to_string())?;
    let sig = Signature::decode(&decode(signature)?).map_err(|e| e.to_string())?;
    key.verify(bytes, &sig, true)
        .map_err(|e| format!("更新验签失败：{e}"))?;
    match sig
        .trusted_comment()
        .split('\t')
        .find_map(|s| s.strip_prefix("version:"))
    {
        Some(v) if v.trim_start_matches('v') != version.trim_start_matches('v') => {
            Err("更新签名版本不匹配".into())
        }
        None if updater["requireSignedVersion"] == true => Err("缺少签名版本".into()),
        _ => Ok(()),
    }
}

async fn check(app: &AppHandle, endpoint: Url) -> Result<Option<Update>, String> {
    let mut builder = app.updater_builder();
    if let Some(proxy) = system_proxy() {
        builder = builder.proxy(proxy);
    }
    let updater = builder
        .endpoints(vec![endpoint])
        .and_then(|builder| builder.build())
        .map_err(|e| e.to_string())?;
    updater.check().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn check_for_update(
    app: AppHandle,
    endpoint: Option<String>,
) -> Result<UpdateCheckResult, String> {
    let url = parse_endpoint(endpoint.as_deref())?;
    let update = check(&app, url.clone()).await?;
    Ok(UpdateCheckResult {
        available: update.is_some(),
        current_version: app.package_info().version.to_string(),
        version: update.as_ref().map(|u| u.version.clone()),
        date: update
            .as_ref()
            .and_then(|u| u.raw_json["pub_date"].as_str())
            .map(String::from),
        history: update
            .as_ref()
            .and_then(|u| u.raw_json["history"].as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default(),
        body: update.and_then(|u| u.body),
        endpoint: url.into(),
    })
}

#[tauri::command]
pub async fn install_update(
    app: AppHandle,
    endpoint: Option<String>,
    expected_version: String,
    download_only: bool,
) -> Result<(), String> {
    let url = parse_endpoint(endpoint.as_deref())?;
    if INSTALLING.swap(true, Ordering::Acquire) {
        return Err("正在安装更新".into());
    }
    let _guard = InstallGuard;
    let update = check(&app, url).await?.ok_or("没有可用更新")?;
    if update.version != expected_version {
        return Err("可用版本已变化，请重新检查更新".into());
    }
    // Keep one verified package for this session. Never hold the lock over an await.
    static STAGED: std::sync::Mutex<Option<(String, Vec<u8>)>> = std::sync::Mutex::new(None);
    let cached = STAGED
        .lock()
        .map_err(|_| "读取更新缓存失败")?
        .take()
        .filter(|(signature, _)| signature == &update.signature);
    let emit = |downloaded, total| {
        let _ = app.emit(
            "update:progress",
            Progress {
                downloaded,
                total,
                version: &update.version,
            },
        );
    };
    let bytes = if let Some((_, bytes)) = cached {
        bytes
    } else if let Some(bytes) =
        parallel_download(&update.download_url, update.proxy.as_ref(), emit).await
    {
        bytes
    } else {
        let mut downloaded = 0;
        update
            .download(
                |size, total| {
                    downloaded += size as u64;
                    emit(downloaded, total);
                },
                || {},
            )
            .await
            .map_err(|e| e.to_string())?
    };
    verify_package(&bytes, &update.signature, &update.version)?;
    if download_only {
        *STAGED.lock().map_err(|_| "保存更新缓存失败")? = Some((update.signature, bytes));
        return Ok(());
    }
    update.install(&bytes).map_err(|e| e.to_string())?;
    app.restart()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxy_formats() {
        for raw in [
            "127.0.0.1:7897",
            "http=127.0.0.1:7897;https=127.0.0.1:7897",
            "http://127.0.0.1:7897",
            "http=localhost:80;https=127.0.0.1:7897",
        ] {
            assert_eq!(parse_proxy(raw).unwrap().as_str(), "http://127.0.0.1:7897/");
        }
        for raw in [
            "",
            "bad",
            ":123",
            "host:0",
            "host:65536",
            "socks://localhost:123",
            "http://host:1/path",
            "https=",
        ] {
            assert!(parse_proxy(raw).is_none(), "{raw}");
        }
    }

    #[test]
    fn exact_ranges() {
        for size in [
            0,
            1,
            CHUNK - 1,
            CHUNK,
            CHUNK + 1,
            2 * CHUNK,
            2 * CHUNK + 1,
            13 * CHUNK + 7,
        ] {
            let mut end = 0;
            for part in ranges(size) {
                assert_eq!(part.start, end);
                assert_eq!(part.len(), CHUNK.min(size - end));
                end = part.end;
            }
            assert_eq!(end, size);
        }
    }

    #[test]
    #[ignore = "downloads the public release without installing it"]
    fn public_release_download() {
        // The plugin normally initializes ring during the update check.
        let _ = rustls::crypto::ring::default_provider().install_default();
        tauri::async_runtime::block_on(async {
            let manifest: serde_json::Value = serde_json::from_slice(
                &reqwest::get(DEFAULT_ENDPOINT)
                    .await
                    .unwrap()
                    .bytes()
                    .await
                    .unwrap(),
            )
            .unwrap();
            let entry = &manifest["platforms"]["windows-x86_64"];
            let url = Url::parse(entry["url"].as_str().unwrap()).unwrap();
            let mut received = 0;
            let mut data = parallel_download(&url, system_proxy().as_ref(), |n, total| {
                assert!(n > received && n <= total.unwrap());
                received = n;
            })
            .await
            .unwrap();
            assert_eq!(received, data.len() as u64);
            let signature = entry["signature"].as_str().unwrap();
            let version = manifest["version"].as_str().unwrap();
            verify_package(&data, signature, version).unwrap();
            data[0] ^= 1;
            assert!(verify_package(&data, signature, version).is_err());
        });
    }

    #[test]
    fn invalid_signature_blocks_install() {
        assert!(verify_package(b"untrusted", "ZmFrZQ==", "1.0.0").is_err());
    }

    #[test]
    fn only_https_with_host() {
        for input in [None, Some(" "), Some(DEFAULT_ENDPOINT)] {
            assert_eq!(parse_endpoint(input).unwrap().as_str(), DEFAULT_ENDPOINT);
        }
        assert!(parse_endpoint(Some("https://example.org:8443/update")).is_ok());
        for input in [
            "http://a",
            "file:///a",
            "https://",
            "https:///a",
            "https://:443",
            "https:a",
        ] {
            assert!(parse_endpoint(Some(input)).is_err(), "{input}");
        }
    }

    #[test]
    fn check_result_contract() {
        let result = UpdateCheckResult {
            available: false,
            current_version: "1".into(),
            version: None,
            body: None,
            history: vec![],
            date: None,
            endpoint: "url".into(),
        };
        assert_eq!(
            serde_json::to_value(result).unwrap(),
            serde_json::json!({
                "available":false,"currentVersion":"1","version":null,"history":[],"body":null,"date":null,"endpoint":"url"
            })
        );
    }
}
