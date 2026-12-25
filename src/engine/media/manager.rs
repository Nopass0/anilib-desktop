//! Media manager: registry of open assets, playback streaming, next-episode prefetch, downloads,
//! cache eviction and progress events.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use super::asset::{asset_id, Asset};
use super::downloads::{target_path, DownloadRecord, DownloadRequest, DownloadStatus, DownloadStore};
use crate::error::{AppError, AppResult};
use crate::events::{names, EventSink};

/// Tunables coming from the user settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MediaTuning {
    /// Parallel connections per asset during playback.
    pub connections: usize,
    /// Chunks to read ahead of the playback position.
    pub readahead_chunks: u64,
    /// Cache size limit in bytes.
    pub cache_limit: u64,
    /// Parallel connections for background prefetch (kept low so playback wins).
    pub prefetch_connections: usize,
    /// Delete cached videos not used for this many days (0 = never).
    pub max_age_days: u64,
    /// Image cache limit in bytes.
    pub image_limit: u64,
    /// System notifications when a title finishes downloading.
    pub notify: bool,
}

impl Default for MediaTuning {
    /// 8 connections, 16 chunks (~16 MiB) read-ahead, 10 GiB cache, 2 prefetch connections,
    /// 30-day expiry, 1 GiB image cache.
    fn default() -> Self {
        Self { connections: 8, readahead_chunks: 16, cache_limit: 10 * 1024 * 1024 * 1024, prefetch_connections: 2, max_age_days: 30, image_limit: 1024 * 1024 * 1024, notify: true }
    }
}

impl MediaTuning {
    /// Apply native playback controls while keeping the other media settings.
    ///
    /// `connections` is the caller-validated per-asset limit and `cache_gib`
    /// is a binary GiB count. As in Tauri, the connection count also sets
    /// read-ahead (twice the count, at least four chunks) and prefetch
    /// concurrency (one third rounded down, with a floor of one).
    /// Storage lifetime, image limit and notification settings stay unchanged.
    pub fn with_playback_limits(mut self, connections: u8, cache_gib: u32) -> Self {
        self.connections = usize::from(connections);
        self.readahead_chunks = (u64::from(connections) * 2).max(4);
        self.prefetch_connections = (self.connections / 3).max(1);
        self.cache_limit = u64::from(cache_gib) * (1 << 30);
        self
    }
}

/// What the player receives after opening a source.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StreamInfo {
    /// Asset id (for progress events).
    pub asset_id: String,
    /// Local URL to put into `<video src>`.
    pub stream_url: String,
    /// File size.
    pub total: u64,
    /// Fraction already on disk.
    pub cached: f64,
    /// `true` when served from a finished download (works offline).
    pub offline: bool,
}

/// Progress report of one asset.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AssetProgress {
    /// Asset id.
    pub asset_id: String,
    /// Bytes on disk.
    pub have: u64,
    /// Total bytes.
    pub total: u64,
    /// Present spans as fractions (seek-bar overlay).
    pub spans: Vec<[f64; 2]>,
    /// Why the asset is active: `playback`, `prefetch` or `download`.
    pub role: String,
}

/// Information about the local streaming server.
#[derive(Debug, Clone)]
pub struct ServerInfo {
    /// Bound port on 127.0.0.1.
    pub port: u16,
    /// Random path secret (other local apps cannot guess the URLs).
    pub token: String,
}

/// Cache usage summary.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CacheUsage {
    /// Total bytes of cached data files.
    pub bytes: u64,
    /// Number of cached files.
    pub files: u64,
    /// Configured limit.
    pub limit: u64,
}

/// Central media service (wrap in `Arc`).
pub struct MediaManager {
    cache_dir: PathBuf,
    downloads_dir: RwLock<PathBuf>,
    http: reqwest::Client,
    tuning: RwLock<MediaTuning>,
    assets: Mutex<HashMap<String, Arc<Asset>>>,
    open_lock: tokio::sync::Mutex<()>,
    roles: Mutex<HashMap<String, &'static str>>,
    prefetch_cancel: Mutex<Option<CancellationToken>>,
    download_cancel: Mutex<HashMap<String, CancellationToken>>,
    download_slots: Arc<Semaphore>,
    pub(crate) downloads: DownloadStore,
    server: RwLock<Option<ServerInfo>>,
    sink: Arc<dyn EventSink>,
    /// Files served by id (`/f/{id}`): saved clips.
    files: Mutex<HashMap<String, PathBuf>>,
    /// Folder of user images (`<app data>/userimg/{kind}`).
    user_dir: RwLock<PathBuf>,
    /// Optional neural depth map service used by `/{token}/depth`.
    #[cfg(feature = "offline-ai")]
    depth: RwLock<Option<Arc<crate::parallax::DepthService>>>,
}

impl MediaManager {
    /// Creates the manager.
    ///
    /// # Arguments
    /// * `cache_dir` – where partial assets live.
    /// * `downloads_dir` – where finished downloads are copied.
    /// * `index_path` – `downloads.json`.
    /// * `tuning` – initial tunables.
    /// * `sink` – event sink.
    pub fn new(cache_dir: PathBuf, downloads_dir: PathBuf, index_path: &Path, tuning: MediaTuning, sink: Arc<dyn EventSink>) -> Arc<Self> {
        let http = reqwest::Client::builder()
            .pool_max_idle_per_host(16)
            .connect_timeout(Duration::from_secs(10))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Arc::new(Self {
            cache_dir,
            downloads_dir: RwLock::new(downloads_dir),
            http,
            tuning: RwLock::new(tuning),
            assets: Mutex::new(HashMap::new()),
            open_lock: tokio::sync::Mutex::new(()),
            roles: Mutex::new(HashMap::new()),
            prefetch_cancel: Mutex::new(None),
            download_cancel: Mutex::new(HashMap::new()),
            download_slots: Arc::new(Semaphore::new(2)),
            downloads: DownloadStore::load(index_path),
            server: RwLock::new(None),
            sink,
            files: Mutex::new(HashMap::new()),
            user_dir: RwLock::new(std::env::temp_dir().join("anilib-userimg")),
            #[cfg(feature = "offline-ai")]
            depth: RwLock::new(None),
        })
    }

    /// Records the streaming server address (called once after it binds).
    pub fn set_server(&self, info: ServerInfo) {
        *self.server.write() = Some(info);
    }

    /// Server info, if started.
    pub fn server(&self) -> Option<ServerInfo> {
        self.server.read().clone()
    }

    /// Directory of the image cache (sibling of the video cache).
    pub fn image_dir(&self) -> PathBuf {
        self.cache_dir.with_file_name("images")
    }

    /// Directory of cached cover depth maps & persistent `.anlp` parallax packs (`<cache>/parallax`).
    pub fn depth_dir(&self) -> PathBuf {
        self.cache_dir.with_file_name("parallax")
    }

    /// Attaches the cover depth estimation service so `/{token}/depth` can serve cached/computed maps.
    #[cfg(feature = "offline-ai")]
    pub fn set_depth_service(&self, svc: Arc<crate::parallax::DepthService>) {
        *self.depth.write() = Some(svc);
    }

    /// Registered depth estimation service, if initialized.
    #[cfg(feature = "offline-ai")]
    pub fn depth_service(&self) -> Option<Arc<crate::parallax::DepthService>> {
        self.depth.read().clone()
    }

    /// Sets the folder for user images (moment snapshots, clip covers).
    pub fn set_user_dir(&self, dir: PathBuf) {
        *self.user_dir.write() = dir;
    }

    /// Path of a user image.
    ///
    /// # Arguments
    /// * `kind` - `moments` or `clips` (validated by the caller).
    /// * `name` - file stem.
    pub fn user_image_path(&self, kind: &str, name: &str) -> PathBuf {
        self.user_dir.read().join(kind).join(format!("{name}.jpg"))
    }

    /// Registers a file to be served under `/f/{id}` and returns its URL.
    ///
    /// # Arguments
    /// * `id` - public id.
    /// * `path` - file on disk.
    pub fn register_file(&self, id: &str, path: PathBuf) -> Option<String> {
        self.files.lock().insert(id.to_owned(), path);
        self.server().map(|s| format!("http://127.0.0.1:{}/{}/f/{}", s.port, s.token, id))
    }

    /// File registered under `id`.
    pub fn registered_file(&self, id: &str) -> Option<PathBuf> {
        self.files.lock().get(id).cloned()
    }

    /// URL prefix of user images (append `{kind}/{name}`).
    pub fn user_image_base(&self) -> Option<String> {
        self.server().map(|s| format!("http://127.0.0.1:{}/{}/u/", s.port, s.token))
    }

    /// Directory of cached episode thumbnails.
    pub fn thumb_dir(&self) -> PathBuf {
        self.cache_dir.with_file_name("thumbs")
    }

    /// Saves a JPEG thumbnail for an episode.
    ///
    /// # Arguments
    /// * `episode_id` - episode.
    /// * `jpeg` - encoded image (max 1 MiB).
    ///
    /// # Errors
    /// AppError::Other for non-JPEG or oversized input; I/O errors.
    pub fn save_thumb(&self, episode_id: i64, jpeg: &[u8]) -> AppResult<()> {
        if jpeg.len() > 1024 * 1024 || jpeg.len() < 3 || jpeg[..2] != [0xff, 0xd8] {
            return Err(AppError::Other("ожидался JPEG до 1 МБ".into()));
        }
        let dir = self.thumb_dir();
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join(format!("{episode_id}.jpg")), jpeg)?;
        Ok(())
    }

    /// Which of the given episodes already have a thumbnail.
    pub fn existing_thumbs(&self, ids: &[i64]) -> Vec<i64> {
        let dir = self.thumb_dir();
        ids.iter().copied().filter(|id| dir.join(format!("{id}.jpg")).exists()).collect()
    }

    /// URL prefix of thumbnails (append the episode id).
    pub fn thumb_base(&self) -> Option<String> {
        self.server().map(|s| format!("http://127.0.0.1:{}/{}/thumb/", s.port, s.token))
    }

    /// Shared HTTP client (CDN downloads and image proxy).
    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    /// Prefix for proxied image URLs: append the percent-encoded remote URL.
    ///
    /// # Returns
    /// `http://127.0.0.1:<port>/<token>/img?u=`, or `None` before the server starts.
    pub fn image_base(&self) -> Option<String> {
        self.server().map(|s| format!("http://127.0.0.1:{}/{}/img?u=", s.port, s.token))
    }

    /// Prefix for cover depth-map URLs: append the percent-encoded remote URL.
    ///
    /// # Returns
    /// `http://127.0.0.1:<port>/<token>/depth?u=`, or `None` before the server starts.
    pub fn depth_base(&self) -> Option<String> {
        self.server().map(|s| format!("http://127.0.0.1:{}/{}/depth?u=", s.port, s.token))
    }

    /// Base prefix (`http://127.0.0.1:<port>/<token>`) for `/parallax`, `/parallax-thumb/{id}` and `/parallax-frame`.
    pub fn parallax_base(&self) -> Option<String> {
        self.server().map(|s| format!("http://127.0.0.1:{}/{}", s.port, s.token))
    }

    /// Updates tunables (new assets use the new connection count).
    pub fn set_tuning(&self, t: MediaTuning) {
        *self.tuning.write() = t;
    }

    /// Apply only the native playback controls with one media-state write lock.
    ///
    /// An already opened asset keeps its own connection budget; future
    /// streams use the new budget. Cache queries and future requests observe the
    /// new limits. This does not force cache eviction or restart playback.
    pub fn set_playback_limits(&self, connections: u8, cache_gib: u32) {
        let mut tuning = self.tuning.write();
        *tuning = tuning.with_playback_limits(connections, cache_gib);
    }

    /// Current tunables.
    pub fn tuning(&self) -> MediaTuning {
        *self.tuning.read()
    }

    /// Changes the downloads folder for future downloads.
    pub fn set_downloads_dir(&self, dir: PathBuf) {
        *self.downloads_dir.write() = dir;
    }

    /// Current downloads folder.
    pub fn downloads_dir(&self) -> PathBuf {
        self.downloads_dir.read().clone()
    }

    /// Looks up an open asset by id.
    pub fn asset(&self, id: &str) -> Option<Arc<Asset>> {
        self.assets.lock().get(id).cloned()
    }

    /// Opens (or returns the already open) asset for `url`.
    ///
    /// # Arguments
    /// * `url` – direct video URL.
    /// * `connections` – parallel connections for this asset when newly opened.
    pub async fn open_asset(&self, url: &str, connections: usize) -> AppResult<Arc<Asset>> {
        let id = asset_id(url);
        if let Some(a) = self.asset(&id) {
            return Ok(a);
        }
        let _guard = self.open_lock.lock().await;
        if let Some(a) = self.asset(&id) {
            return Ok(a);
        }
        let a = Asset::open(&self.cache_dir, url, self.http.clone(), connections).await?;
        self.assets.lock().insert(id, a.clone());
        Ok(a)
    }

    /// Prepares a source for playback.
    ///
    /// How it works: a finished download of the same URL is served straight from the downloads
    /// folder (offline). Otherwise the chunked asset is opened and its first chunks are scheduled
    /// immediately so the first frame appears quickly.
    ///
    /// # Arguments
    /// * `url` – direct video URL.
    /// * `light` – for thumbnails / seek previews: no initial chunk scheduling and the returned URL
    ///   disables read-ahead (`?ra=0`), so only the bytes actually decoded are fetched.
    ///
    /// # Errors
    /// [`AppError::Other`] when the streaming server is not running; network errors when probing.
    pub async fn open_stream(&self, url: &str, light: bool) -> AppResult<StreamInfo> {
        let server = self.server().ok_or_else(|| AppError::Other("видеосервер не запущен".into()))?;
        let id = asset_id(url);
        if let Some(rec) = self.downloads.get(&id).filter(|r| r.status == DownloadStatus::Done) {
            if rec.file_path.as_deref().is_some_and(|p| Path::new(p).exists()) {
                return Ok(StreamInfo {
                    stream_url: format!("http://127.0.0.1:{}/{}/d/{}", server.port, server.token, id),
                    asset_id: id,
                    total: rec.total,
                    cached: 1.0,
                    offline: true,
                });
            }
        }
        let tuning = self.tuning();
        let a = self.open_asset(url, tuning.connections).await?;
        if !light {
            self.roles.lock().insert(a.id.clone(), "playback");
            a.schedule(0..tuning.readahead_chunks.min(6));
        }
        let (have, total) = a.progress();
        Ok(StreamInfo {
            stream_url: format!("http://127.0.0.1:{}/{}/a/{}{}", server.port, server.token, a.id, if light { "?ra=0" } else { "" }),
            asset_id: a.id.clone(),
            total,
            cached: if total == 0 { 0.0 } else { have as f64 / total as f64 },
            offline: false,
        })
    }

    /// Prefetches the given sources one after another in the background, replacing any previous
    /// prefetch job. Uses few connections so the current playback keeps priority.
    ///
    /// # Arguments
    /// * `self_arc` – the manager.
    /// * `urls` – sources in priority order (usually the next 1–3 episodes in max quality).
    pub fn prefetch(self_arc: &Arc<Self>, urls: Vec<String>) {
        let token = CancellationToken::new();
        if let Some(old) = self_arc.prefetch_cancel.lock().replace(token.clone()) {
            old.cancel();
        }
        let me = self_arc.clone();
        spawn_media_task(async move {
            for url in urls {
                if token.is_cancelled() {
                    break;
                }
                let id = asset_id(&url);
                if me.downloads.get(&id).is_some_and(|r| r.status == DownloadStatus::Done) {
                    continue;
                }
                let tuning = me.tuning();
                let Ok(a) = me.open_asset(&url, tuning.connections).await else { continue };
                me.roles.lock().entry(a.id.clone()).or_insert("prefetch");
                let _ = me.evict_cache().await;
                if a.fill_all(token.clone(), tuning.prefetch_connections).await.is_err() {
                    break;
                }
            }
        });
    }

    /// Cancels the running prefetch (e.g. when the player is closed).
    pub fn cancel_prefetch(&self) {
        if let Some(t) = self.prefetch_cancel.lock().take() {
            t.cancel();
        }
    }

    /// Queues a download (returns immediately; progress arrives via events).
    ///
    /// # Arguments
    /// * `self_arc` – the manager.
    /// * `req` – what to download.
    ///
    /// # Returns
    /// The new (or existing) record.
    pub fn start_download(self_arc: &Arc<Self>, req: DownloadRequest) -> AppResult<DownloadRecord> {
        let id = asset_id(&req.url);
        if let Some(existing) = self_arc.downloads.get(&id) {
            let running = self_arc.download_cancel.lock().contains_key(&id);
            // Finished, or already being worked on → nothing to do. Failed/cancelled → restart.
            if existing.status == DownloadStatus::Done || running {
                return Ok(existing);
            }
        }
        let rec = DownloadRecord {
            id: id.clone(),
            request: req,
            status: DownloadStatus::Queued,
            received: 0,
            total: 0,
            file_path: None,
            error: None,
            created_at: crate::auth::now_ms(),
        };
        self_arc.downloads.upsert(rec.clone())?;
        Self::spawn_download(self_arc, id);
        self_arc.emit_downloads();
        Ok(rec)
    }

    /// Restarts every queued download (called at startup).
    pub fn resume_downloads(self_arc: &Arc<Self>) {
        for r in self_arc.downloads.list() {
            if r.status == DownloadStatus::Queued {
                Self::spawn_download(self_arc, r.id);
            }
        }
    }

    /// Spawns the worker for one download record.
    fn spawn_download(self_arc: &Arc<Self>, id: String) {
        let token = CancellationToken::new();
        self_arc.download_cancel.lock().insert(id.clone(), token.clone());
        let me = self_arc.clone();
        spawn_media_task(async move {
            let result = me.run_download(&id, token).await;
            me.download_cancel.lock().remove(&id);
            if let Err(e) = result {
                let status = if e == AppError::Cancelled { DownloadStatus::Cancelled } else { DownloadStatus::Error };
                let _ = me.downloads.update(&id, |r| {
                    r.status = status;
                    r.error = Some(e.to_string());
                });
            }
            me.emit_downloads();
        });
    }

    /// Download worker: wait for a slot, fill the asset, copy it to the downloads folder.
    async fn run_download(&self, id: &str, cancel: CancellationToken) -> AppResult<()> {
        let rec = self.downloads.get(id).ok_or_else(|| AppError::Other("загрузка не найдена".into()))?;
        let _slot = tokio::select! {
            s = self.download_slots.clone().acquire_owned() => s.map_err(|e| AppError::Other(e.to_string()))?,
            _ = cancel.cancelled() => return Err(AppError::Cancelled),
        };
        self.downloads.update(id, |r| {
            r.status = DownloadStatus::Downloading;
            r.error = None;
        })?;
        self.emit_downloads();
        // Network failures are retried with growing pauses; already downloaded chunks are kept on
        // disk (chunk bitmap), so every retry continues exactly where the previous one stopped.
        let mut attempt: u32 = 0;
        let asset = loop {
            let tuning = self.tuning();
            let step = async {
                let asset = self.open_asset(&rec.request.url, tuning.connections).await?;
                self.roles.lock().insert(asset.id.clone(), "download");
                asset.fill_all(cancel.clone(), tuning.connections).await?;
                Ok::<_, AppError>(asset)
            };
            match step.await {
                Ok(a) => break a,
                Err(AppError::Cancelled) => return Err(AppError::Cancelled),
                Err(e) if attempt < 60 => {
                    attempt += 1;
                    let wait = retry_delay(attempt);
                    self.downloads.update(id, |r| r.error = Some(format!("{e}. Повтор через {} с (попытка {attempt})", wait.as_secs())))?;
                    self.emit_downloads();
                    tokio::select! {
                        _ = tokio::time::sleep(wait) => {}
                        _ = cancel.cancelled() => return Err(AppError::Cancelled),
                    }
                }
                Err(e) => return Err(e),
            }
        };
        let target = target_path(&self.downloads_dir(), &rec.request);
        if let Some(dir) = target.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let src = asset.data_path.clone();
        let dst = target.clone();
        tokio::task::spawn_blocking(move || std::fs::copy(src, dst)).await.map_err(|e| AppError::Other(e.to_string()))??;
        let (have, total) = asset.progress();
        self.downloads.update(id, |r| {
            r.status = DownloadStatus::Done;
            r.received = have;
            r.total = total;
            r.error = None;
            r.file_path = Some(target.to_string_lossy().into_owned());
        })?;
        self.notify_if_title_complete(rec.request.anime_id);
        Ok(())
    }

    /// Sends a system notification when every queued episode of a title has finished.
    fn notify_if_title_complete(&self, anime_id: i64) {
        if !self.tuning().notify {
            return;
        }
        let all: Vec<DownloadRecord> = self.downloads.list().into_iter().filter(|r| r.request.anime_id == anime_id).collect();
        let pending = all.iter().any(|r| matches!(r.status, DownloadStatus::Queued | DownloadStatus::Downloading));
        if pending {
            return;
        }
        let done = all.iter().filter(|r| r.status == DownloadStatus::Done).count();
        if let Some(first) = all.first() {
            let body = if done == 1 { format!("Серия {} скачана", first.request.episode_number) } else { format!("Скачано серий: {done}. Можно смотреть офлайн") };
            self.sink.notify(&first.request.title, &body);
        }
    }

    /// Removes every download of a title (optionally deleting files).
    ///
    /// # Arguments
    /// * `anime_id` - title id.
    /// * `delete_files` - also delete the finished files.
    ///
    /// # Returns
    /// Number of removed records.
    pub fn remove_title_downloads(&self, anime_id: i64, delete_files: bool) -> AppResult<usize> {
        let ids: Vec<String> = self.downloads.list().into_iter().filter(|r| r.request.anime_id == anime_id).map(|r| r.id).collect();
        for id in &ids {
            self.remove_download(id, delete_files)?;
        }
        Ok(ids.len())
    }

    /// Cancels a running/queued download.
    pub fn cancel_download(&self, id: &str) {
        if let Some(t) = self.download_cancel.lock().get(id) {
            t.cancel();
        }
    }

    /// Deletes a download record and optionally its file.
    ///
    /// # Arguments
    /// * `id` – record id.
    /// * `delete_file` – also delete the finished `.mp4`.
    pub fn remove_download(&self, id: &str, delete_file: bool) -> AppResult<()> {
        self.cancel_download(id);
        if let Some(r) = self.downloads.remove(id)? {
            if delete_file {
                if let Some(p) = r.file_path {
                    let _ = std::fs::remove_file(p);
                }
            }
        }
        self.emit_downloads();
        Ok(())
    }

    /// Path of a finished download (used by the streaming server).
    pub fn download_file(&self, id: &str) -> Option<PathBuf> {
        self.downloads.get(id).filter(|r| r.status == DownloadStatus::Done).and_then(|r| r.file_path).map(PathBuf::from)
    }

    /// Emits the full download list.
    fn emit_downloads(&self) {
        self.sink.emit_json(names::DOWNLOADS_CHANGED, serde_json::to_value(self.downloads.list()).unwrap_or_default());
    }

    /// Progress of every asset that is busy (or just finished) – emitted by [`MediaManager::run_ticker`].
    ///
    /// # Arguments
    /// * `prev_active` – ids that were busy on the previous tick (they get one final report).
    ///
    /// # Returns
    /// `(reports, ids busy now)`.
    pub fn collect_progress(&self, prev_active: &HashSet<String>) -> (Vec<AssetProgress>, HashSet<String>) {
        let assets: Vec<Arc<Asset>> = self.assets.lock().values().cloned().collect();
        let roles = self.roles.lock().clone();
        let mut now_active = HashSet::new();
        let mut out = Vec::new();
        for a in assets {
            let busy = a.active_jobs() > 0;
            if busy {
                now_active.insert(a.id.clone());
            }
            if busy || prev_active.contains(&a.id) {
                let (have, total) = a.progress();
                if roles.get(&a.id) == Some(&"download") {
                    self.downloads.set_progress(&a.id, have, total);
                }
                out.push(AssetProgress { asset_id: a.id.clone(), have, total, spans: a.spans(), role: roles.get(&a.id).copied().unwrap_or("playback").into() });
            }
        }
        (out, now_active)
    }

    /// Periodically emits progress events (spawn once at startup).
    pub async fn run_ticker(self: Arc<Self>) {
        let mut prev = HashSet::new();
        let mut tick: u32 = 0;
        loop {
            tokio::time::sleep(Duration::from_millis(700)).await;
            let (reports, active) = self.collect_progress(&prev);
            if !reports.is_empty() {
                self.sink.emit_json(names::MEDIA_PROGRESS, serde_json::to_value(&reports).unwrap_or_default());
                if reports.iter().any(|r| r.role == "download") {
                    self.emit_downloads();
                }
            }
            prev = active;
            tick = tick.wrapping_add(1);
            if tick == 20 || tick % 1200 == 0 {
                let _ = self.evict_cache().await;
            }
        }
    }

    /// Progress of one asset (used by the player when it opens).
    pub fn progress_of(&self, id: &str) -> Option<AssetProgress> {
        let a = self.asset(id)?;
        let (have, total) = a.progress();
        Some(AssetProgress { asset_id: id.into(), have, total, spans: a.spans(), role: self.roles.lock().get(id).copied().unwrap_or("playback").into() })
    }

    /// Cache usage.
    pub fn cache_usage(&self) -> CacheUsage {
        let (bytes, files) = cache_files(&self.cache_dir).iter().fold((0, 0), |(b, n), f| (b + f.size, n + 1));
        CacheUsage { bytes, files, limit: self.tuning().cache_limit }
    }

    /// Deletes least-recently-used cached files until the cache fits the limit.
    /// Assets that are busy or used in the last 10 minutes are kept.
    pub async fn evict_cache(&self) -> AppResult<u64> {
        let limit = self.tuning().cache_limit;
        let protected: HashSet<String> = self
            .assets
            .lock()
            .values()
            .filter(|a| a.active_jobs() > 0 || crate::auth::now_ms() - a.last_access() < 10 * 60 * 1000)
            .map(|a| a.id.clone())
            .collect();
        let files = cache_files(&self.cache_dir);
        let max_age = self.tuning().max_age_days;
        let mut victims = plan_eviction(&files, limit, &protected);
        if max_age > 0 {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            for f in plan_expiry(&files, now, max_age * 86_400, &protected) {
                if !victims.iter().any(|v| v.id == f.id) {
                    victims.push(f);
                }
            }
        }
        let _ = trim_dir(&self.image_dir(), self.tuning().image_limit);
        let _ = trim_dir(&self.depth_dir(), self.tuning().image_limit / 2);
        let mut freed = 0;
        for v in victims {
            if let Some(a) = self.assets.lock().remove(&v.id) {
                a.remove_files();
            } else {
                let _ = std::fs::remove_file(self.cache_dir.join(format!("{}.bin", v.id)));
                let _ = std::fs::remove_file(self.cache_dir.join(format!("{}.json", v.id)));
            }
            freed += v.size;
        }
        Ok(freed)
    }

    /// Removes every cached file that is not currently busy.
    pub async fn clear_cache(&self) -> AppResult<u64> {
        let busy: HashSet<String> = self.assets.lock().values().filter(|a| a.active_jobs() > 0).map(|a| a.id.clone()).collect();
        let files = cache_files(&self.cache_dir);
        let victims = plan_eviction(&files, 0, &busy);
        let mut freed = 0;
        for v in victims {
            if let Some(a) = self.assets.lock().remove(&v.id) {
                a.remove_files();
            } else {
                let _ = std::fs::remove_file(self.cache_dir.join(format!("{}.bin", v.id)));
                let _ = std::fs::remove_file(self.cache_dir.join(format!("{}.json", v.id)));
            }
            freed += v.size;
        }
        freed += trim_dir(&self.depth_dir(), 0);
        Ok(freed)
    }
}

/// A cached data file on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedFile {
    /// Asset id.
    pub id: String,
    /// Size in bytes.
    pub size: u64,
    /// Last modification (unix seconds).
    pub modified: u64,
}

/// Lists `*.bin` files in the cache folder.
fn cache_files(dir: &Path) -> Vec<CachedFile> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    rd.filter_map(Result::ok)
        .filter_map(|e| {
            let p = e.path();
            if p.extension()?.to_str()? != "bin" {
                return None;
            }
            let md = e.metadata().ok()?;
            let modified = md.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
            Some(CachedFile { id: p.file_stem()?.to_str()?.to_owned(), size: md.len(), modified })
        })
        .collect()
}

/// Files older than `max_age_secs` (by modification time), except protected ones.
///
/// # Arguments
/// * `files` - cached files.
/// * `now` - current unix seconds.
/// * `max_age_secs` - maximum age.
/// * `protected` - ids to keep.
pub fn plan_expiry(files: &[CachedFile], now: u64, max_age_secs: u64, protected: &HashSet<String>) -> Vec<CachedFile> {
    files.iter().filter(|f| !protected.contains(&f.id) && now.saturating_sub(f.modified) > max_age_secs).cloned().collect()
}

/// Deletes the oldest files of a flat directory until its total size is `<= limit`.
///
/// # Arguments
/// * `dir` - directory (e.g. the image cache).
/// * `limit` - byte limit.
///
/// # Returns
/// Freed bytes.
pub fn trim_dir(dir: &Path, limit: u64) -> u64 {
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    let mut files: Vec<(PathBuf, u64, std::time::SystemTime)> = rd
        .filter_map(Result::ok)
        .filter_map(|e| {
            let md = e.metadata().ok()?;
            md.is_file().then(|| (e.path(), md.len(), md.modified().unwrap_or(std::time::UNIX_EPOCH)))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort_by_key(|f| f.2);
    let mut freed = 0;
    for (p, size, _) in files {
        if total <= limit {
            break;
        }
        if std::fs::remove_file(&p).is_ok() {
            total -= size;
            freed += size;
        }
    }
    freed
}

/// Pause before download retry `attempt` (1-based): 2, 4, 8 … capped at 60 s.
pub fn retry_delay(attempt: u32) -> Duration {
    Duration::from_secs((1u64 << attempt.min(6)).min(60))
}

/// Chooses files to delete (oldest first) so the remaining total is `<= limit`.
///
/// # Arguments
/// * `files` – cached files.
/// * `limit` – byte limit.
/// * `protected` – ids that must not be deleted.
///
/// # Returns
/// Files to delete.
pub fn plan_eviction(files: &[CachedFile], limit: u64, protected: &HashSet<String>) -> Vec<CachedFile> {
    let mut total: u64 = files.iter().map(|f| f.size).sum();
    let mut candidates: Vec<&CachedFile> = files.iter().filter(|f| !protected.contains(&f.id)).collect();
    candidates.sort_by_key(|f| f.modified);
    let mut out = Vec::new();
    for f in candidates {
        if total <= limit {
            break;
        }
        total = total.saturating_sub(f.size);
        out.push(f.clone());
    }
    out
}

/// Keep synchronous UI callbacks usable outside an entered runtime.
fn spawn_media_task(task: impl std::future::Future<Output = ()> + Send + 'static) {
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        handle.spawn(task);
        return;
    }

    // Never construct a runtime per request. The fallback exists for synchronous clients.
    static RUNTIME: std::sync::OnceLock<tokio::runtime::Runtime> = std::sync::OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("anilib-media")
            .enable_all()
            .build()
            .expect("create the AniLib media runtime")
    }).spawn(task);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::NullSink;
    use crate::media::asset::tests::{payload, spawn_cdn};

    #[test]
    fn expiry_and_dir_trim() {
        let f = |id: &str, modified| CachedFile { id: id.into(), size: 10, modified };
        let files = vec![f("old", 0), f("new", 1000)];
        let v = plan_expiry(&files, 1000, 500, &HashSet::new());
        assert_eq!(v.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), vec!["old"]);
        assert!(plan_expiry(&files, 1000, 500, &["old".to_string()].into()).is_empty());
        let dir = tempfile::tempdir().expect("tmp");
        for i in 0..5 {
            std::fs::write(dir.path().join(format!("{i}")), vec![0u8; 100]).expect("w");
        }
        assert_eq!(trim_dir(dir.path(), 250), 300);
        assert_eq!(retry_delay(1), Duration::from_secs(2));
        assert_eq!(retry_delay(20), Duration::from_secs(60));
    }

    #[test]
    fn eviction_deletes_oldest_unprotected_until_under_limit() {
        let f = |id: &str, size, modified| CachedFile { id: id.into(), size, modified };
        let files = vec![f("a", 50, 1), f("b", 50, 2), f("c", 50, 3)];
        let protected: HashSet<String> = ["a".to_string()].into();
        let v = plan_eviction(&files, 60, &protected);
        assert_eq!(v.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), vec!["b", "c"]);
        assert!(plan_eviction(&files, 1000, &HashSet::new()).is_empty());
    }

    /// Regression: sync native callbacks run on the main thread without a Tokio runtime; spawning
    /// background work from there used to abort the whole app.
    #[test]
    fn spawning_work_outside_a_runtime_does_not_panic() {
        let dir = tempfile::tempdir().expect("tmp");
        let m = MediaManager::new(dir.path().join("c"), dir.path().join("d"), &dir.path().join("i.json"), MediaTuning::default(), Arc::new(NullSink));
        MediaManager::prefetch(&m, vec!["http://127.0.0.1:1/x.mp4".into()]);
        m.cancel_prefetch();
        let req = DownloadRequest {
            url: "http://127.0.0.1:1/y.mp4".into(),
            anime_id: 1,
            slug_url: "1--a".into(),
            title: "t".into(),
            cover: None,
            episode_id: 1,
            episode_number: "1".into(),
            team: "T".into(),
            quality: 720,
        };
        let rec = MediaManager::start_download(&m, req).expect("queued");
        m.cancel_download(&rec.id);
    }

    #[tokio::test]
    async fn native_playback_limits_reach_new_assets_and_keep_old_stream_state() {
        let (old_url, _) = spawn_cdn(payload(4800)).await;
        let (new_url, _) = spawn_cdn(payload(8100)).await;
        let dir = tempfile::tempdir().unwrap();
        let initial = MediaTuning {
            max_age_days: 17,
            image_limit: 234_567,
            notify: false,
            ..MediaTuning::default()
        }.with_playback_limits(16, 1);
        let manager = MediaManager::new(
            dir.path().join("cache"), dir.path().join("downloads"),
            &dir.path().join("downloads.json"), initial, Arc::new(NullSink),
        );
        manager.set_server(ServerInfo { port: 1, token: "test".into() });
        assert_eq!(manager.cache_usage().limit, 1 << 30);
        assert_eq!((manager.tuning().readahead_chunks, manager.tuning().prefetch_connections), (32, 5));
        let old = manager.open_stream(&old_url, true).await.unwrap();
        let old_asset = manager.asset(&old.asset_id).unwrap();
        assert_eq!(old_asset.available_connections_for_test(), 16);
        manager.set_playback_limits(1, 11);
        let snapshot = manager.tuning();
        assert_eq!((snapshot.readahead_chunks, snapshot.prefetch_connections, snapshot.max_age_days, snapshot.image_limit, snapshot.notify),
                   (4, 1, 17, 234_567, false));
        assert_eq!(manager.cache_usage().limit, 11 << 30);
        let repeated = manager.open_stream(&old_url, true).await.unwrap();
        assert_eq!(repeated, old);
        assert!(Arc::ptr_eq(&old_asset, &manager.asset(&repeated.asset_id).unwrap()));
        assert_eq!(old_asset.available_connections_for_test(), 16);
        let new = manager.open_stream(&new_url, true).await.unwrap();
        assert_ne!(new.asset_id, old.asset_id);
        assert_eq!(manager.asset(&new.asset_id).unwrap().available_connections_for_test(), 1);
        assert_eq!(new.total, 8100);
    }

    #[tokio::test]
    async fn download_completes_and_is_served_offline() {
        let (url, _) = spawn_cdn(payload(5000)).await;
        let dir = tempfile::tempdir().expect("tmp");
        let m = MediaManager::new(dir.path().join("cache"), dir.path().join("dl"), &dir.path().join("downloads.json"), MediaTuning::default(), Arc::new(NullSink));
        m.set_server(ServerInfo { port: 1, token: "t".into() });
        let req = DownloadRequest {
            url: url.clone(),
            anime_id: 1,
            slug_url: "1--a".into(),
            title: "Тест".into(),
            cover: None,
            episode_id: 9,
            episode_number: "1".into(),
            team: "T".into(),
            quality: 720,
        };
        let rec = MediaManager::start_download(&m, req).expect("start");
        for _ in 0..200 {
            if m.downloads.get(&rec.id).is_some_and(|r| r.status == DownloadStatus::Done) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let done = m.downloads.get(&rec.id).expect("rec");
        assert_eq!(done.status, DownloadStatus::Done, "{:?}", done.error);
        let path = done.file_path.expect("path");
        assert_eq!(std::fs::read(&path).expect("read").len(), 5000);
        let info = m.open_stream(&url, false).await.expect("stream");
        assert!(info.offline);
        assert!(info.stream_url.ends_with(&format!("/t/d/{}", rec.id)));
    }
}
