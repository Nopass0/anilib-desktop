//! A remote video file mirrored on disk chunk by chunk.
//!
//! This is what makes playback start fast and seeking smooth: the file is split into fixed-size
//! chunks that are downloaded **in parallel over several connections** (a single HTTP stream from
//! the CDN is often slower than the video bitrate at 1080p). Downloaded chunks are kept in a sparse
//! file, so re-watching, seeking backwards, downloads and next-episode prefetch all reuse them.

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use futures_util::future::{BoxFuture, Shared};
use futures_util::FutureExt;
use parking_lot::Mutex;
use tokio::sync::Semaphore;

use super::chunkmap::ChunkMap;
use super::range::{chunk_bounds, chunk_of, parse_content_range_total, ByteRange};
use crate::error::{AppError, AppResult};
use crate::net::client::{SITE_URL, USER_AGENT};
use crate::net::limiter::backoff_delay;

/// Default chunk size: 1 MiB. Smaller chunks spread over more connections start playback and
/// seeks faster and keep thumbnail/preview reads cheap.
pub const CHUNK_SIZE: u64 = 1024 * 1024;

/// Shared future of one chunk download.
type ChunkJob = Shared<BoxFuture<'static, AppResult<()>>>;

/// A partially or fully downloaded remote file.
pub struct Asset {
    /// Stable id (hash of the URL).
    pub id: String,
    /// Source URL.
    pub url: String,
    /// Sparse data file.
    pub data_path: PathBuf,
    meta_path: PathBuf,
    total: u64,
    chunk_size: u64,
    file: Arc<File>,
    map: Mutex<ChunkMap>,
    jobs: Mutex<HashMap<u64, ChunkJob>>,
    http: reqwest::Client,
    connections: Arc<Semaphore>,
    last_access: AtomicI64,
}

impl std::fmt::Debug for Asset {
    /// Short debug representation (id, size, progress).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Asset").field("id", &self.id).field("total", &self.total).field("present", &self.map.lock().present()).finish()
    }
}

/// Stable asset id for a URL.
///
/// # Arguments
/// * `url` – source URL.
///
/// # Returns
/// First 24 hex chars of `sha256(url)`.
pub fn asset_id(url: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(url.as_bytes()).iter().take(12).map(|b| format!("{b:02x}")).collect()
}

/// Writes `buf` at `offset` without moving a shared cursor.
fn pwrite_all(file: &File, mut buf: &[u8], mut offset: u64) -> std::io::Result<()> {
    while !buf.is_empty() {
        #[cfg(windows)]
        let n = std::os::windows::fs::FileExt::seek_write(file, buf, offset)?;
        #[cfg(unix)]
        let n = std::os::unix::fs::FileExt::write_at(file, buf, offset)?;
        if n == 0 {
            return Err(std::io::Error::new(std::io::ErrorKind::WriteZero, "write returned 0"));
        }
        buf = &buf[n..];
        offset += n as u64;
    }
    Ok(())
}

/// Reads exactly `buf.len()` bytes at `offset`.
fn pread_exact(file: &File, mut buf: &mut [u8], mut offset: u64) -> std::io::Result<()> {
    while !buf.is_empty() {
        #[cfg(windows)]
        let n = std::os::windows::fs::FileExt::seek_read(file, buf, offset)?;
        #[cfg(unix)]
        let n = std::os::unix::fs::FileExt::read_at(file, buf, offset)?;
        if n == 0 {
            return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "short read"));
        }
        buf = &mut buf[n..];
        offset += n as u64;
    }
    Ok(())
}

/// Builds a request with the headers the CDN expects.
fn cdn_request(http: &reqwest::Client, url: &str, range: ByteRange) -> reqwest::RequestBuilder {
    http.get(url)
        .header("User-Agent", USER_AGENT)
        .header("Referer", format!("{SITE_URL}/"))
        .header("Origin", SITE_URL)
        .header("Range", format!("bytes={}-{}", range.start, range.end))
}

/// Asks the CDN for the file size with a 1-byte range request.
///
/// # Errors
/// [`AppError::Http`] / [`AppError::Network`] when the CDN is unreachable or does not support ranges.
async fn probe_size(http: &reqwest::Client, url: &str) -> AppResult<u64> {
    let res = cdn_request(http, url, ByteRange { start: 0, end: 0 }).send().await?;
    let status = res.status();
    if status.as_u16() == 206 {
        if let Some(t) = res.headers().get("content-range").and_then(|v| v.to_str().ok()).and_then(parse_content_range_total) {
            return Ok(t);
        }
    }
    if status.is_success() {
        if let Some(len) = res.content_length().filter(|l| *l > 1) {
            return Ok(len);
        }
    }
    Err(AppError::Http { status: status.as_u16(), message: "видеосервер не отдал размер файла".into() })
}

impl Asset {
    /// Opens (or resumes) an asset in `dir`.
    ///
    /// How it works: a matching sidecar → resume with its bitmap; otherwise probe the size with a
    /// 1-byte range request, pre-allocate a sparse file and start with an empty bitmap.
    ///
    /// # Arguments
    /// * `dir` – cache directory.
    /// * `url` – source URL.
    /// * `http` – shared client.
    /// * `connections` – max parallel chunk downloads for this asset.
    ///
    /// # Errors
    /// Network errors while probing, I/O errors while creating the file.
    pub async fn open(dir: &Path, url: &str, http: reqwest::Client, connections: usize) -> AppResult<Arc<Self>> {
        Self::open_with_chunk(dir, url, http, connections, CHUNK_SIZE).await
    }

    /// Same as [`Asset::open`] with a custom chunk size (used by tests).
    pub async fn open_with_chunk(dir: &Path, url: &str, http: reqwest::Client, connections: usize, chunk_size: u64) -> AppResult<Arc<Self>> {
        std::fs::create_dir_all(dir)?;
        let id = asset_id(url);
        let data_path = dir.join(format!("{id}.bin"));
        let meta_path = dir.join(format!("{id}.json"));
        let map = match ChunkMap::load_matching(&meta_path, url, None, chunk_size).filter(|_| data_path.exists()) {
            Some(m) => m,
            None => {
                let total = probe_size(&http, url).await?;
                let m = ChunkMap::new(url, total, chunk_size);
                let f = OpenOptions::new().create(true).truncate(true).write(true).open(&data_path)?;
                f.set_len(total)?;
                m.save(&meta_path)?;
                m
            }
        };
        let file = OpenOptions::new().read(true).write(true).open(&data_path)?;
        Ok(Arc::new(Self {
            id,
            url: url.to_owned(),
            data_path,
            meta_path,
            total: map.total,
            chunk_size,
            file: Arc::new(file),
            map: Mutex::new(map),
            jobs: Mutex::new(HashMap::new()),
            http,
            connections: Arc::new(Semaphore::new(connections.max(1))),
            last_access: AtomicI64::new(crate::auth::now_ms()),
        }))
    }

    #[cfg(test)]
    pub(crate) fn available_connections_for_test(&self) -> usize {
        self.connections.available_permits()
    }

    /// File size in bytes.
    pub fn total(&self) -> u64 {
        self.total
    }

    /// Chunk size in bytes.
    pub fn chunk_size(&self) -> u64 {
        self.chunk_size
    }

    /// `(present_bytes, total_bytes)`.
    pub fn progress(&self) -> (u64, u64) {
        (self.map.lock().present_bytes(), self.total)
    }

    /// Present spans as fractions (for the seek bar).
    pub fn spans(&self) -> Vec<[f64; 2]> {
        self.map.lock().spans()
    }

    /// Whether the whole file is on disk.
    pub fn complete(&self) -> bool {
        self.map.lock().complete()
    }

    /// Unix ms of the last read (for cache eviction).
    pub fn last_access(&self) -> i64 {
        self.last_access.load(Ordering::Relaxed)
    }

    /// Number of chunk downloads currently running or queued.
    pub fn active_jobs(&self) -> usize {
        self.jobs.lock().len()
    }

    /// Ensures chunk `idx` is on disk, starting (or joining) its download.
    ///
    /// The download runs in a spawned task, so it completes even if the caller (e.g. a cancelled
    /// HTTP response) goes away; concurrent callers share the same job.
    ///
    /// # Arguments
    /// * `idx` – chunk index.
    pub async fn ensure_chunk(self: &Arc<Self>, idx: u64) -> AppResult<()> {
        if self.map.lock().has(idx) {
            return Ok(());
        }
        self.job(idx).await
    }

    /// Schedules chunk downloads without waiting (read-ahead / prefetch).
    ///
    /// # Arguments
    /// * `indices` – chunks to fetch; already present ones are skipped.
    pub fn schedule(self: &Arc<Self>, indices: impl IntoIterator<Item = u64>) {
        for idx in indices {
            if !self.map.lock().has(idx) {
                drop(self.job(idx));
            }
        }
    }

    /// Returns the shared job for chunk `idx`, creating and spawning it if needed.
    fn job(self: &Arc<Self>, idx: u64) -> ChunkJob {
        let mut jobs = self.jobs.lock();
        if let Some(j) = jobs.get(&idx) {
            return j.clone();
        }
        let me = self.clone();
        let handle = tokio::spawn(async move {
            let r = me.download_chunk(idx).await;
            me.jobs.lock().remove(&idx);
            r
        });
        let job: ChunkJob = async move { handle.await.unwrap_or_else(|e| Err(AppError::Other(e.to_string()))) }.boxed().shared();
        jobs.insert(idx, job.clone());
        job
    }

    /// Downloads one chunk with retries and writes it into the sparse file.
    async fn download_chunk(self: &Arc<Self>, idx: u64) -> AppResult<()> {
        let _permit = self.connections.acquire().await.map_err(|e| AppError::Other(e.to_string()))?;
        if self.map.lock().has(idx) {
            return Ok(());
        }
        let range = chunk_bounds(idx, self.chunk_size, self.total);
        let mut last_err = AppError::Network("нет ответа".into());
        for attempt in 0..5u32 {
            if attempt > 0 {
                tokio::time::sleep(backoff_delay(attempt - 1, Duration::from_millis(400), Duration::from_secs(8), rand::random())).await;
            }
            match self.fetch_range(range).await {
                Ok(bytes) => {
                    let file = self.file.clone();
                    tokio::task::spawn_blocking(move || pwrite_all(&file, &bytes, range.start))
                        .await
                        .map_err(|e| AppError::Other(e.to_string()))??;
                    let snapshot = {
                        let mut m = self.map.lock();
                        m.set(idx);
                        m.clone()
                    };
                    snapshot.save(&self.meta_path)?;
                    return Ok(());
                }
                Err(e) => last_err = e,
            }
        }
        Err(last_err)
    }

    /// GETs a byte range and validates its length.
    async fn fetch_range(&self, range: ByteRange) -> AppResult<Bytes> {
        let res = cdn_request(&self.http, &self.url, range).timeout(Duration::from_secs(45)).send().await?;
        let status = res.status().as_u16();
        if status != 206 && !(status == 200 && range.start == 0 && range.end + 1 == self.total) {
            return Err(AppError::Http { status, message: "видеосервер не поддержал Range".into() });
        }
        let bytes = res.bytes().await?;
        if bytes.len() as u64 != range.len() {
            return Err(AppError::Network(format!("получено {} из {} байт", bytes.len(), range.len())));
        }
        Ok(bytes)
    }

    /// Reads `[start, end]` from disk, downloading missing chunks first and scheduling `readahead`
    /// chunks after the range.
    ///
    /// # Arguments
    /// * `range` – inclusive byte range within the file.
    /// * `readahead` – number of chunks to prefetch after the range end.
    ///
    /// # Returns
    /// The requested bytes.
    pub async fn read(self: &Arc<Self>, range: ByteRange, readahead: u64) -> AppResult<Bytes> {
        self.last_access.store(crate::auth::now_ms(), Ordering::Relaxed);
        let first = chunk_of(range.start, self.chunk_size);
        let last = chunk_of(range.end, self.chunk_size);
        let n_chunks = self.map.lock().chunks();
        self.schedule((first..=last).chain(last + 1..(last + 1 + readahead).min(n_chunks)));
        for idx in first..=last {
            self.ensure_chunk(idx).await?;
        }
        let file = self.file.clone();
        let len = range.len() as usize;
        let buf = tokio::task::spawn_blocking(move || {
            let mut buf = vec![0u8; len];
            pread_exact(&file, &mut buf, range.start).map(|_| buf)
        })
        .await
        .map_err(|e| AppError::Other(e.to_string()))??;
        Ok(Bytes::from(buf))
    }

    /// Downloads every missing chunk, reporting progress after each one.
    ///
    /// # Arguments
    /// * `cancel` – stops scheduling new chunks when cancelled.
    /// * `parallel` – how many chunks to keep in flight.
    ///
    /// # Errors
    /// The first chunk error, or [`AppError::Cancelled`].
    pub async fn fill_all(self: &Arc<Self>, cancel: tokio_util::sync::CancellationToken, parallel: usize) -> AppResult<()> {
        let missing = { self.map.lock().missing_in(0, u64::MAX) };
        let mut in_flight = futures_util::stream::FuturesUnordered::new();
        let mut iter = missing.into_iter();
        loop {
            while in_flight.len() < parallel.max(1) && !cancel.is_cancelled() {
                match iter.next() {
                    Some(idx) => in_flight.push(self.ensure_chunk(idx)),
                    None => break,
                }
            }
            if in_flight.is_empty() {
                break;
            }
            tokio::select! {
                r = futures_util::StreamExt::next(&mut in_flight) => {
                    if let Some(Err(e)) = r { return Err(e); }
                }
                _ = cancel.cancelled() => return Err(AppError::Cancelled),
            }
        }
        if cancel.is_cancelled() && !self.complete() {
            return Err(AppError::Cancelled);
        }
        Ok(())
    }

    /// Deletes the data file and sidecar (the asset must not be used afterwards).
    pub fn remove_files(&self) {
        let _ = std::fs::remove_file(&self.data_path);
        let _ = std::fs::remove_file(&self.meta_path);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use axum::extract::State;
    use axum::http::{HeaderMap, StatusCode};
    use axum::response::IntoResponse;
    use std::sync::atomic::AtomicUsize;

    /// Mock CDN serving `body` with Range support; counts requests.
    pub(crate) async fn spawn_cdn(body: Arc<Vec<u8>>) -> (String, Arc<AtomicUsize>) {
        let hits = Arc::new(AtomicUsize::new(0));
        async fn handler(State((body, hits)): State<(Arc<Vec<u8>>, Arc<AtomicUsize>)>, headers: HeaderMap) -> axum::response::Response {
            hits.fetch_add(1, Ordering::SeqCst);
            let total = body.len() as u64;
            match crate::media::range::parse_range(headers.get("range").and_then(|v| v.to_str().ok()), total) {
                crate::media::range::RangeRequest::Partial(r) => (
                    StatusCode::PARTIAL_CONTENT,
                    [("content-range", format!("bytes {}-{}/{}", r.start, r.end, total))],
                    body[r.start as usize..=r.end as usize].to_vec(),
                )
                    .into_response(),
                _ => (StatusCode::OK, body.to_vec()).into_response(),
            }
        }
        let app = axum::Router::new().route("/v.mp4", axum::routing::get(handler)).with_state((body, hits.clone()));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (format!("http://{addr}/v.mp4"), hits)
    }

    /// Deterministic test payload.
    pub(crate) fn payload(n: usize) -> Arc<Vec<u8>> {
        Arc::new((0..n).map(|i| (i * 7 % 251) as u8).collect())
    }

    #[test]
    fn asset_id_is_stable() {
        assert_eq!(asset_id("a"), asset_id("a"));
        assert_ne!(asset_id("a"), asset_id("b"));
        assert_eq!(asset_id("a").len(), 24);
    }

    #[tokio::test]
    async fn reads_ranges_and_fills_in_parallel_then_resumes_from_disk() {
        let body = payload(10_000);
        let (url, hits) = spawn_cdn(body.clone()).await;
        let dir = tempfile::tempdir().expect("tmp");
        let a = Asset::open_with_chunk(dir.path(), &url, reqwest::Client::new(), 4, 1000).await.expect("open");
        assert_eq!(a.total(), 10_000);

        let got = a.read(ByteRange { start: 1500, end: 2600 }, 0).await.expect("read");
        assert_eq!(&got[..], &body[1500..=2600]);
        assert!(!a.complete());

        a.fill_all(tokio_util::sync::CancellationToken::new(), 3).await.expect("fill");
        assert!(a.complete());
        assert_eq!(a.progress(), (10_000, 10_000));
        let before = hits.load(Ordering::SeqCst);
        drop(a);

        // Re-open: sidecar says complete → no network at all.
        let b = Asset::open_with_chunk(dir.path(), &url, reqwest::Client::new(), 4, 1000).await.expect("reopen");
        let all = b.read(ByteRange { start: 0, end: 9_999 }, 0).await.expect("read all");
        assert_eq!(&all[..], &body[..]);
        assert_eq!(hits.load(Ordering::SeqCst), before);
    }

    #[tokio::test]
    async fn cancelled_fill_reports_cancelled() {
        let (url, _) = spawn_cdn(payload(50_000)).await;
        let dir = tempfile::tempdir().expect("tmp");
        let a = Asset::open_with_chunk(dir.path(), &url, reqwest::Client::new(), 1, 1000).await.expect("open");
        let c = tokio_util::sync::CancellationToken::new();
        c.cancel();
        assert_eq!(a.fill_all(c, 1).await, Err(AppError::Cancelled));
    }
}
