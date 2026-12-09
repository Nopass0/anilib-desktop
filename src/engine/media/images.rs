//! Image proxy with a disk cache for covers, backgrounds and avatars.
//!
//! The UI loads every remote picture through `http://127.0.0.1:<port>/<token>/img?u=<url>`:
//! * images are fetched by Rust with the headers the CDN expects (no UI-client referrer/tracking
//!   rules can block them);
//! * each image is downloaded once and kept on disk, so lists render instantly on the next visit
//!   and work offline;
//! * only known AniLib CDN hosts are allowed (the proxy cannot be abused as an open relay).

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use bytes::Bytes;
use parking_lot::Mutex;
use tokio::sync::{Notify, Semaphore};

use crate::error::{AppError, AppResult};
use crate::net::client::{SITE_URL, USER_AGENT};

const MEM_MAX_ITEMS: usize = 64;
const MEM_MAX_BYTES: usize = 12 * 1024 * 1024;
const MAX_INFLIGHT_DOWNLOADS: usize = 8;
static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

struct MemCache {
    total_bytes: usize,
    order: VecDeque<(PathBuf, Bytes, &'static str)>,
    map: HashMap<PathBuf, (Bytes, &'static str)>,
}

impl MemCache {
    fn new() -> Self {
        Self { total_bytes: 0, order: VecDeque::new(), map: HashMap::new() }
    }

    fn get(&mut self, key: &Path) -> Option<(Bytes, &'static str)> {
        let hit = self.map.get(key).cloned()?;
        self.order.retain(|(k, _, _)| k != key);
        self.order.push_back((key.to_path_buf(), hit.0.clone(), hit.1));
        Some(hit)
    }

    fn put(&mut self, key: PathBuf, bytes: Bytes, mime: &'static str) {
        if bytes.len() > MEM_MAX_BYTES / 3 {
            return;
        }
        if let Some((prev, _)) = self.map.remove(&key) {
            self.total_bytes = self.total_bytes.saturating_sub(prev.len());
            self.order.retain(|(k, _, _)| k != &key);
        }
        self.total_bytes += bytes.len();
        self.order.push_back((key.clone(), bytes.clone(), mime));
        self.map.insert(key, (bytes, mime));
        while self.order.len() > MEM_MAX_ITEMS || self.total_bytes > MEM_MAX_BYTES {
            let Some((old_k, old_b, _)) = self.order.pop_front() else {
                break;
            };
            self.map.remove(&old_k);
            self.total_bytes = self.total_bytes.saturating_sub(old_b.len());
        }
    }
}

fn mem_cache() -> &'static Mutex<MemCache> {
    static CACHE: OnceLock<Mutex<MemCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(MemCache::new()))
}

fn inflight_map() -> &'static Mutex<HashMap<PathBuf, Arc<Notify>>> {
    static MAP: OnceLock<Mutex<HashMap<PathBuf, Arc<Notify>>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

fn fetch_semaphore() -> &'static Semaphore {
    static SEM: OnceLock<Semaphore> = OnceLock::new();
    SEM.get_or_init(|| Semaphore::new(MAX_INFLIGHT_DOWNLOADS))
}

/// Host suffixes the proxy is allowed to fetch from.
/// The network moves covers between CDNs from time to time (e.g. `cover.imglib.info` →
/// `cover.mixlib.me`), so every known AniLib/lib.social domain family is listed here.
const ALLOWED_SUFFIXES: [&str; 10] = ["imglib.info", "mixlib.me", "cdnlibs.org", "lib.social", "animelib.org", "animelib.me", "hentaicdn.org", "mangalib.me", "hentaicdn.me", "cdnlibs.me"];

/// Maximum image size accepted from the CDN (15 MiB).
const MAX_BYTES: usize = 15 * 1024 * 1024;

/// Read cache entries only after the same byte ceiling used by network responses.
async fn read_bounded(path: &Path) -> Option<Vec<u8>> {
    use tokio::io::AsyncReadExt;
    let mut file = tokio::fs::File::open(path).await.ok()?.take(MAX_BYTES as u64 + 1);
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).await.ok()?;
    (!bytes.is_empty() && bytes.len() <= MAX_BYTES).then_some(bytes)
}

/// Checks that `raw` is an https URL on an allowed CDN host.
///
/// # Arguments
/// * `raw` – URL from the query string.
///
/// # Returns
/// The parsed URL.
///
/// # Errors
/// [`AppError::Other`] for invalid URLs, non-https schemes or foreign hosts.
pub fn validate(raw: &str) -> AppResult<url::Url> {
    let u = url::Url::parse(raw).map_err(|e| AppError::Other(format!("плохой URL картинки: {e}")))?;
    let host = u.host_str().unwrap_or_default().to_ascii_lowercase();
    let ok_host = ALLOWED_SUFFIXES.iter().any(|s| host == *s || host.ends_with(&format!(".{s}")));
    if u.scheme() != "https" || !ok_host {
        return Err(AppError::Other(format!("хост картинки не разрешён: {host}")));
    }
    Ok(u)
}

/// Cache file name for a URL (`sha256` prefix).
///
/// # Arguments
/// * `url` – normalised URL.
pub fn cache_key(url: &str) -> String {
    crate::media::asset::asset_id(url)
}

/// Guesses a MIME type from magic bytes (fallback `image/jpeg`).
///
/// # Arguments
/// * `b` – file head.
pub fn sniff_mime(b: &[u8]) -> &'static str {
    match b {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [b'G', b'I', b'F', ..] => "image/gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        [_, _, _, _, b'f', b't', b'y', b'p', b'a', b'v', b'i', b'f', ..] => "image/avif",
        [b'<', ..] => "image/svg+xml",
        _ => "image/jpeg",
    }
}

/// Returns the image bytes from the disk cache or downloads and stores them.
///
/// # Arguments
/// * `dir` – cache directory.
/// * `http` – shared client.
/// * `raw` – image URL.
///
/// # Returns
/// `(bytes, mime type)`.
///
/// # Errors
/// Validation, network or HTTP errors.
pub async fn fetch_cached(dir: &Path, http: &reqwest::Client, raw: &str) -> AppResult<(Bytes, &'static str)> {
    let url = validate(raw)?;
    let path: PathBuf = dir.join(cache_key(url.as_str()));

    if let Some(hit) = mem_cache().lock().get(&path) {
        return Ok(hit);
    }

    if let Some(b) = read_bounded(&path).await {
        if !b.is_empty() {
            let mime = sniff_mime(&b);
            let bytes = Bytes::from(b);
            mem_cache().lock().put(path, bytes.clone(), mime);
            return Ok((bytes, mime));
        }
    }

    // Coalesce concurrent requests for the same URL: only one task hits the CDN.
    enum Role {
        Leader(Arc<Notify>),
        Follower(Arc<Notify>),
    }
    let role = {
        let mut map = inflight_map().lock();
        if let Some(n) = map.get(&path) {
            Role::Follower(Arc::clone(n))
        } else {
            let n = Arc::new(Notify::new());
            map.insert(path.clone(), Arc::clone(&n));
            Role::Leader(n)
        }
    };

    struct InflightGuard(PathBuf, Arc<Notify>);
    impl Drop for InflightGuard {
        fn drop(&mut self) {
            inflight_map().lock().remove(&self.0);
            self.1.notify_waiters();
        }
    }
    let leader_notify = match role {
        Role::Leader(n) => Some(n),
        Role::Follower(notify) => {
            notify.notified().await;
            if let Some(hit) = mem_cache().lock().get(&path) {
                return Ok(hit);
            }
            if let Some(b) = read_bounded(&path).await {
                if !b.is_empty() {
                    let mime = sniff_mime(&b);
                    return Ok((Bytes::from(b), mime));
                }
            }
            None
        }
    };
    let _guard = leader_notify.map(|n| InflightGuard(path.clone(), n));

    let _permit = fetch_semaphore().acquire().await.map_err(|_| AppError::Other("ошибка очереди загрузки картинок".into()))?;
    let mut res = http
        .get(url.as_str())
        .header("User-Agent", USER_AGENT)
        .header("Referer", format!("{SITE_URL}/"))
        .header("Accept", "image/webp,image/png,image/jpeg,image/*;q=0.8")
        .timeout(Duration::from_secs(12))
        .send()
        .await?;
    let status = res.status();
    if !status.is_success() {
        return Err(AppError::Http { status: status.as_u16(), message: "картинка недоступна".into() });
    }
    if res.content_length().is_some_and(|size| size > MAX_BYTES as u64) {
        return Err(AppError::Other("картинка слишком большая".into()));
    }
    let mut body = Vec::new();
    while let Some(chunk) = res.chunk().await? {
        if chunk.len() > MAX_BYTES.saturating_sub(body.len()) {
            return Err(AppError::Other("картинка слишком большая".into()));
        }
        body.extend_from_slice(&chunk);
    }
    if body.is_empty() {
        return Err(AppError::Other("картинка пустая".into()));
    }
    let bytes = Bytes::from(body);
    let mime = sniff_mime(&bytes);
    mem_cache().lock().put(path.clone(), bytes.clone(), mime);
    tokio::fs::create_dir_all(dir).await?;
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("tmp.{seq}"));
    tokio::fs::write(&tmp, &bytes).await?;
    let _ = tokio::fs::rename(&tmp, &path).await;
    Ok((bytes, mime))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_hosts_and_schemes() {
        assert!(validate("https://cover.imglib.info/uploads/a.jpg").is_ok());
        assert!(validate("https://cover.hentaicdn.org/uploads/a.jpg").is_ok());
        assert!(validate("https://api.cdnlibs.org/x.png").is_ok());
        assert!(validate("https://cover.mixlib.me/uploads/anime/1/cover/a.jpg").is_ok());
        assert!(validate("http://cover.imglib.info/a.jpg").is_err(), "http is rejected");
        assert!(validate("https://evil.com/a.jpg").is_err());
        assert!(validate("https://imglib.info.evil.com/a.jpg").is_err());
        assert!(validate("not a url").is_err());
    }

    #[test]
    fn sniffs_common_formats() {
        assert_eq!(sniff_mime(&[0x89, b'P', b'N', b'G', 0]), "image/png");
        assert_eq!(sniff_mime(b"RIFF\0\0\0\0WEBPVP8"), "image/webp");
        assert_eq!(sniff_mime(&[0xff, 0xd8, 0xff]), "image/jpeg");
        assert_eq!(sniff_mime(b"GIF89a"), "image/gif");
    }

    #[tokio::test]
    async fn rejects_foreign_hosts_before_any_network() {
        let dir = tempfile::tempdir().expect("tmp");
        let r = fetch_cached(dir.path(), &reqwest::Client::new(), "https://example.com/a.jpg").await;
        assert!(r.is_err());
    }

    #[tokio::test]
    async fn mem_cache_serves_disk_entry_after_file_removal() {
        let dir = tempfile::tempdir().expect("tmp");
        let url = "https://cover.imglib.info/uploads/mem_test.jpg";
        let path = dir.path().join(cache_key(url));
        let payload = vec![0xff, 0xd8, 0xff, 0x00, 0x11];
        std::fs::write(&path, &payload).expect("seed");
        let (first, mime) = fetch_cached(dir.path(), &reqwest::Client::new(), url).await.expect("first read");
        assert_eq!(mime, "image/jpeg");
        assert_eq!(&first[..], &payload[..]);
        std::fs::remove_file(&path).expect("unlink");
        let (second, _) = fetch_cached(dir.path(), &reqwest::Client::new(), url).await.expect("ram hit");
        assert_eq!(&second[..], &payload[..]);
    }
}
