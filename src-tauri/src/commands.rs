//! Tauri commands – the IPC surface used by the frontend (`src/lib/ipc.ts` mirrors every one).
//!
//! JS calls use camelCase argument names; Tauri maps them to the snake_case parameters below.

use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use serde_json::json;
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder, WindowEvent};

use crate::api::models::*;
use crate::api::{resolve_video_url, AnimeApi};
use crate::auth::{authorize_url, inspect_callback, import_comparison_session, CallbackOutcome, Pkce, OAUTH_CLIENT_ID, REDIRECT_URI};
use crate::error::{AppError, AppResult};
use crate::events::{names, EventSink, TauriSink};
use crate::checkpoints::{Checkpoint, CheckpointStore};
use crate::clips::{ClipMeta, ClipRecord, ClipStore};
use crate::library::{History, WatchEntry};
use crate::mt::models::ModelState;
use crate::mt::BuiltinTranslator;
use crate::media::downloads::{DownloadRecord, DownloadRequest};
use crate::media::manager::{AssetProgress, CacheUsage, StreamInfo};
use crate::media::MediaManager;
use crate::ocr::{Frame, OcrResult, OcrService, OcrStatus};
use crate::settings::{Settings, SettingsStore};
use crate::translate::{Translator, TranslatorConfig, TranslatorStatus};

/// Everything the commands need, registered with `app.manage`.
pub struct AppState {
    /// Typed API.
    pub api: AnimeApi,
    /// Serializes login, import and logout transitions across windows.
    pub auth_transition: tokio::sync::Mutex<()>,
    /// Media pipeline.
    pub media: Arc<MediaManager>,
    /// OCR.
    pub ocr: Arc<OcrService>,
    /// Translator.
    pub translator: Translator,
    /// Settings.
    pub settings: SettingsStore,
    /// Watch history.
    pub history: History,
    /// Built-in offline translator.
    pub builtin_mt: BuiltinTranslator,
    /// Model download in progress.
    pub mt_downloading: std::sync::atomic::AtomicBool,
    /// User checkpoints.
    pub checkpoints: CheckpointStore,
    /// Saved clips.
    pub clips: ClipStore,
    /// Per-title opening fingerprints.
    pub openings: crate::openings::OpeningStore,
}

/// Installed state of the built-in offline models (translators + cover depth + anime upscaler).
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MtStatus {
    /// Per-model state.
    pub models: Vec<ModelState>,
    /// All translation models (`ja-en` + `en-ru`) installed.
    pub ready: bool,
    /// Any 3D geometry model (`moge`, `depth`, or `depth-mini`) installed.
    pub depth_ready: bool,
    /// Microsoft MoGe-2 Normal FP16 (`moge`) installed.
    pub moge_ready: bool,
    /// TripoSR 3D character figure model (`triposr`) installed.
    pub triposr_ready: bool,
    /// Real-ESRGAN AnimeVideo-v3 model (`upscale`) installed.
    pub upscale_ready: bool,
    /// D3-Edge (`vllm-sr/d3-edge`) multimodal decision model (`decide`) installed.
    pub decide_ready: bool,
    /// Active ML compute backend description (`GPU` vs multi-threaded `CPU`).
    pub compute_backend: String,
    /// A model download is currently running.
    pub downloading: bool,
}

// ───────────────────────────── settings ─────────────────────────────

/// Returns the current settings.
#[tauri::command]
pub fn settings_get(state: State<'_, AppState>) -> Settings {
    state.settings.get()
}

/// Saves settings and applies media-related ones immediately.
///
/// # Arguments
/// * `settings` – full settings object from the UI.
///
/// # Returns
/// The stored (sanitised) settings.
#[tauri::command]
pub fn settings_set(state: State<'_, AppState>, settings: Settings) -> AppResult<Settings> {
    let s = state.settings.set(settings)?;
    state.media.set_tuning(s.media_tuning());
    if let Some(dir) = &s.downloads_dir {
        state.media.set_downloads_dir(dir.into());
    }
    Ok(s)
}

// ───────────────────────────── support ─────────────────────────────

#[tauri::command]
pub fn open_devtools(window: tauri::WebviewWindow) {
    #[cfg(debug_assertions)]
    window.open_devtools();
}

// ───────────────────────────── auth ─────────────────────────────

/// Current user or `null` when logged out / token rejected.
#[tauri::command]
pub async fn auth_status(state: State<'_, AppState>) -> AppResult<Option<User>> {
    match state.api.me().await {
        Ok(u) => Ok(Some(u)),
        Err(AppError::Auth(_)) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Opens the official login page in a separate window and completes the OAuth PKCE flow.
///
/// How it works: the login window navigates freely on `auth.lib.social`; when it is about to open
/// the registered callback URL we cancel that navigation, read `code` + `state`, close the window
/// and exchange the code for tokens. The password is typed on the official page only.
///
/// # Returns
/// The logged-in user.
///
/// # Errors
/// [`AppError::Auth`] if the user closes the window, denies access or the exchange fails.
#[tauri::command]
pub async fn auth_login(app: AppHandle, state: State<'_, AppState>) -> AppResult<User> {
    let _transition = state.auth_transition.try_lock().map_err(|_| auth_busy())?;
    let pkce = Pkce::generate();
    let url: tauri::Url = authorize_url(&pkce).parse().map_err(|e: url::ParseError| AppError::Other(e.to_string()))?;
    let (tx, rx) = tokio::sync::oneshot::channel::<Result<String, String>>();
    let tx = Arc::new(Mutex::new(Some(tx)));

    if let Some(old) = app.get_webview_window("login") {
        let _ = old.close();
    }
    let expected_state = pkce.state.clone();
    let tx_nav = tx.clone();
    let window = WebviewWindowBuilder::new(&app, "login", WebviewUrl::External(url))
        .title("Вход в AniLib")
        .inner_size(480.0, 760.0)
        .center()
        .on_navigation(move |u| match inspect_callback(u, &expected_state) {
            CallbackOutcome::NotCallback => true,
            CallbackOutcome::Code(code) => {
                if let Some(t) = tx_nav.lock().take() {
                    let _ = t.send(Ok(code));
                }
                false
            }
            CallbackOutcome::Error(e) => {
                if let Some(t) = tx_nav.lock().take() {
                    let _ = t.send(Err(e));
                }
                false
            }
        })
        .build()?;
    let tx_close = tx.clone();
    window.on_window_event(move |e| {
        if matches!(e, WindowEvent::Destroyed) {
            if let Some(t) = tx_close.lock().take() {
                let _ = t.send(Err("окно входа закрыто".into()));
            }
        }
    });

    let outcome = tokio::time::timeout(Duration::from_secs(900), rx).await;
    let _ = window.close();
    let code = match outcome {
        Ok(Ok(Ok(code))) => code,
        Ok(Ok(Err(e))) => return Err(AppError::Auth(e)),
        Ok(Err(_)) => return Err(AppError::Auth("вход прерван".into())),
        Err(_) => return Err(AppError::Auth("время ожидания входа истекло".into())),
    };
    let token = state
        .api
        .persistent_client()
        .token_request(json!({
            "grant_type": "authorization_code",
            "client_id": OAUTH_CLIENT_ID,
            "redirect_uri": REDIRECT_URI,
            "code_verifier": pkce.verifier,
            "code": code,
        }))
        .await?;
    let regular = state.api.persistent_client();
    regular.tokens().set(Some(token))?;
    regular.cache().clear();
    state.api.set_comparison(None);
    let me = state.api.me().await?;
    TauriSink(app.clone()).emit_json(names::AUTH_CHANGED, serde_json::to_value(&me)?);
    Ok(me)
}

fn auth_busy() -> AppError {
    AppError::Auth("Дождитесь завершения текущей операции входа".into())
}

/// Accepts a raw bearer or session JSON from the main window. Only the verified,
/// in-memory client becomes active; an invalid import leaves the current session intact.
#[tauri::command]
pub async fn auth_import(window: tauri::WebviewWindow, app: AppHandle, state: State<'_, AppState>, json: String) -> AppResult<User> {
    let url = window.url()?;
    let bundled = matches!((url.scheme(), url.host_str()),
        ("tauri", Some("localhost")) | ("http" | "https", Some("tauri.localhost")))
        && url.port().is_none() && url.username().is_empty() && url.password().is_none();
    let dev = cfg!(debug_assertions)
        && app.config().build.dev_url.as_ref().is_some_and(|local| local.origin() == url.origin());
    if window.label() != "main" || !(bundled || dev) {
        return Err(AppError::Auth("Импорт доступен только в основном окне AniLib".into()));
    }
    let _transition = state.auth_transition.try_lock().map_err(|_| auth_busy())?;
    let me = import_comparison_session(&state.api, json).await?;
    TauriSink(app).emit_json(names::AUTH_CHANGED, serde_json::to_value(&me)?);
    Ok(me)
}

/// Forgets both temporary and regular credentials on explicit logout.
#[tauri::command]
pub fn auth_logout(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    let _transition = state.auth_transition.try_lock().map_err(|_| auth_busy())?;
    let regular = state.api.persistent_client();
    regular.tokens().set(None)?;
    regular.cache().clear();
    state.api.set_comparison(None);
    TauriSink(app).emit_json(names::AUTH_CHANGED, serde_json::Value::Null);
    Ok(())
}

// ───────────────────────────── catalog / titles ─────────────────────────────

/// Catalog search.
#[tauri::command]
pub async fn api_catalog(state: State<'_, AppState>, filter: CatalogFilter) -> AppResult<Page<AnimeSummary>> {
    state.api.catalog(&filter).await
}

/// New releases feed.
#[tauri::command]
pub async fn api_latest(state: State<'_, AppState>, page: u32) -> AppResult<Page<AnimeSummary>> {
    state.api.latest(page).await
}

/// Title details.
#[tauri::command]
pub async fn api_title(state: State<'_, AppState>, slug: String) -> AppResult<AnimeDetails> {
    state.api.title(&slug).await
}

/// Related titles.
#[tauri::command]
pub async fn api_relations(state: State<'_, AppState>, slug: String) -> AppResult<Vec<RelatedEntry>> {
    state.api.relations(&slug).await
}

/// Similar titles.
#[tauri::command]
pub async fn api_similar(state: State<'_, AppState>, slug: String) -> AppResult<Vec<SimilarEntry>> {
    state.api.similar(&slug).await
}

/// Episodes of a title.
#[tauri::command]
pub async fn api_episodes(state: State<'_, AppState>, anime_id: i64) -> AppResult<Vec<Episode>> {
    state.api.episodes(anime_id).await
}

/// One episode with players.
#[tauri::command]
pub async fn api_episode(state: State<'_, AppState>, episode_id: i64) -> AppResult<Episode> {
    state.api.episode(episode_id).await
}

/// Dictionaries.
#[tauri::command]
pub async fn api_constants(state: State<'_, AppState>) -> AppResult<Constants> {
    state.api.constants().await
}

/// Bookmark folders.
#[tauri::command]
pub async fn api_folders(state: State<'_, AppState>) -> AppResult<Vec<BookmarkFolder>> {
    state.api.folders().await
}

/// Bookmarks of a folder.
#[tauri::command]
pub async fn api_bookmarks(state: State<'_, AppState>, folder_id: i64, page: u32, sort_by: Option<String>, q: Option<String>) -> AppResult<Page<Bookmark>> {
    state.api.bookmarks(folder_id, page, sort_by, q).await
}

/// Puts a title into a folder (creates or moves its bookmark).
///
/// # Arguments
/// * `slug_url` – title slug.
/// * `folder_id` – target folder.
#[tauri::command]
pub async fn api_set_bookmark(state: State<'_, AppState>, slug_url: String, folder_id: i64) -> AppResult<()> {
    state.api.set_bookmark(&slug_url, folder_id).await
}

/// Removes a bookmark.
#[tauri::command]
pub async fn api_remove_bookmark(state: State<'_, AppState>, bookmark_id: i64) -> AppResult<()> {
    state.api.remove_bookmark(bookmark_id).await
}

// ───────────────────────────── media ─────────────────────────────

/// Resolves a player's relative video `href` into an absolute CDN URL.
///
/// # Arguments
/// * `video_domain` – `Player.video_domain`.
/// * `href` – `VideoQuality.href`.
#[tauri::command]
pub async fn media_resolve(state: State<'_, AppState>, video_domain: Option<String>, href: String) -> AppResult<String> {
    let c = state.api.constants().await?;
    resolve_video_url(&c.video_servers, video_domain.as_deref(), &href)
}

/// Prefix of proxied image URLs (`…/img?u=`); the UI appends `encodeURIComponent(url)`.
///
/// # Errors
/// [`AppError::Other`] if the local server is not running.
#[tauri::command]
pub fn image_base(state: State<'_, AppState>) -> AppResult<String> {
    state.media.image_base().ok_or_else(|| AppError::Other("сервер картинок не запущен".into()))
}

/// Prefix of cover depth-map URLs (`…/depth?u=`); the UI appends `encodeURIComponent(url)`.
///
/// # Errors
/// [`AppError::Other`] if the local server is not running.
#[tauri::command]
pub fn depth_base(state: State<'_, AppState>) -> AppResult<String> {
    state.media.depth_base().ok_or_else(|| AppError::Other("сервер глубины не запущен".into()))
}

/// Base URL (`http://127.0.0.1:<port>/<token>`) for `.anlp` 3D parallax routes (`/parallax`, `/parallax-thumb`, `/parallax-frame`).
#[tauri::command]
pub fn parallax_base(state: State<'_, AppState>) -> AppResult<String> {
    state.media.parallax_base().ok_or_else(|| AppError::Other("сервер параллакса не запущен".into()))
}

/// Opens a source through the local proxy.
///
/// # Arguments
/// * `url` - direct CDN URL.
/// * `light` - thumbnails / seek previews: no read-ahead.
#[tauri::command]
pub async fn media_open(state: State<'_, AppState>, url: String, light: Option<bool>) -> AppResult<StreamInfo> {
    state.media.open_stream(&url, light.unwrap_or(false)).await
}

/// Current progress of an asset.
#[tauri::command]
pub fn media_progress(state: State<'_, AppState>, asset_id: String) -> Option<AssetProgress> {
    state.media.progress_of(&asset_id)
}

/// Prefetches upcoming episodes in the background (replaces the previous prefetch).
#[tauri::command]
pub async fn media_prefetch(state: State<'_, AppState>, urls: Vec<String>) -> AppResult<()> {
    // Async so it runs inside the Tokio runtime (the manager spawns background tasks).
    MediaManager::prefetch(&state.media, urls);
    Ok(())
}

/// Stops background prefetch.
#[tauri::command]
pub fn media_stop_prefetch(state: State<'_, AppState>) {
    state.media.cancel_prefetch();
}

/// Download list.
#[tauri::command]
pub fn downloads_list(state: State<'_, AppState>) -> Vec<DownloadRecord> {
    state.media.downloads.list()
}

/// Starts a download.
#[tauri::command]
pub async fn download_start(state: State<'_, AppState>, request: DownloadRequest) -> AppResult<DownloadRecord> {
    MediaManager::start_download(&state.media, request)
}

/// Cancels a download.
#[tauri::command]
pub fn download_cancel(state: State<'_, AppState>, id: String) {
    state.media.cancel_download(&id);
}

/// Removes a download (optionally deleting the file).
#[tauri::command]
pub fn download_remove(state: State<'_, AppState>, id: String, delete_file: bool) -> AppResult<()> {
    state.media.remove_download(&id, delete_file)
}

/// Removes all downloads of a title.
///
/// # Returns
/// Number of removed downloads.
#[tauri::command]
pub fn download_remove_title(state: State<'_, AppState>, anime_id: i64, delete_files: bool) -> AppResult<usize> {
    state.media.remove_title_downloads(anime_id, delete_files)
}

/// Opens (or reuses) the always-on-top picture-in-picture window.
///
/// # Arguments
/// * `src` - local stream URL (already cached → starts instantly).
/// * `title` - caption.
/// * `time` - start position in seconds.
#[tauri::command]
pub async fn pip_open(app: AppHandle, src: String, title: String, time: f64, sub: Option<String>, sub_format: Option<String>) -> AppResult<()> {
    let enc = |s: &str| -> String { url::form_urlencoded::byte_serialize(s.as_bytes()).collect() };
    let mut route = format!("index.html#/pip?src={}&t={}&title={}", enc(&src), time.max(0.0), enc(&title));
    if let Some(sub) = sub.filter(|s| !s.is_empty()) {
        route.push_str(&format!("&sub={}&fmt={}", enc(&sub), enc(sub_format.as_deref().unwrap_or("vtt"))));
    }
    if let Some(w) = app.get_webview_window("pip") {
        let _ = w.close();
    }
    let mut b = WebviewWindowBuilder::new(&app, "pip", WebviewUrl::App(route.into()))
        .title(format!("{title} — картинка в картинке"))
        .inner_size(560.0, 315.0)
        .min_inner_size(260.0, 146.0)
        .decorations(false)
        .always_on_top(true)
        .resizable(true)
        .shadow(true);
    // Bottom-right corner of the main window's monitor.
    if let Some(m) = app.get_webview_window("main").and_then(|w| w.current_monitor().ok().flatten()) {
        let scale = m.scale_factor();
        let (pos, size) = (m.position().to_logical::<f64>(scale), m.size().to_logical::<f64>(scale));
        b = b.position(pos.x + size.width - 560.0 - 24.0, pos.y + size.height - 315.0 - 72.0);
    }
    b.build()?;
    Ok(())
}

/// Dims other monitors ("lights off") with click-through black overlay windows, or removes them.
///
/// # Arguments
/// * `on` - create (true) or close (false) the overlays.
/// * `opacity` - 0.3..1.
#[tauri::command]
pub async fn dim_screens(app: AppHandle, on: bool, opacity: f64) -> AppResult<()> {
    for (label, w) in app.webview_windows() {
        if label.starts_with("dim-") {
            let _ = w.close();
        }
    }
    if !on {
        return Ok(());
    }
    let main = app.get_webview_window("main").ok_or_else(|| AppError::Other("нет главного окна".into()))?;
    let current = main.current_monitor()?.map(|m| (m.position().x, m.position().y));
    for (i, m) in main.available_monitors()?.into_iter().enumerate() {
        if Some((m.position().x, m.position().y)) == current {
            continue;
        }
        let route = format!("index.html#/dim?o={:.2}", opacity.clamp(0.3, 1.0));
        let w = WebviewWindowBuilder::new(&app, format!("dim-{i}"), WebviewUrl::App(route.into()))
            .decorations(false)
            .transparent(true)
            .always_on_top(true)
            .skip_taskbar(true)
            .focused(false)
            .shadow(false)
            .visible(false)
            .build()?;
        w.set_position(*m.position())?;
        w.set_size(*m.size())?;
        w.set_ignore_cursor_events(true)?;
        w.show()?;
    }
    let _ = main.set_focus();
    Ok(())
}

/// Current downloads folder.
#[tauri::command]
pub fn downloads_dir(state: State<'_, AppState>) -> String {
    state.media.downloads_dir().to_string_lossy().into_owned()
}

/// Cache usage.
#[tauri::command]
pub fn cache_usage(state: State<'_, AppState>) -> CacheUsage {
    state.media.cache_usage()
}

/// Clears the video cache; returns freed bytes.
#[tauri::command]
pub async fn cache_clear(state: State<'_, AppState>) -> AppResult<u64> {
    state.media.clear_cache().await
}

// ───────────────────────────── OCR / translation ─────────────────────────────

/// OCR availability.
#[tauri::command]
pub async fn ocr_status(state: State<'_, AppState>) -> AppResult<OcrStatus> {
    Ok(state.ocr.status().await)
}

/// Recognises text in a raw RGBA frame.
///
/// The body is binary (`Uint8Array`) to avoid JSON-encoding megabytes of pixels; dimensions come
/// in the `x-width` / `x-height` headers, `x-force: 1` bypasses the unchanged-frame shortcut and
/// `x-ahead: 1` marks a look-ahead frame (recognised into the cache only).
#[tauri::command]
pub async fn ocr_frame(request: tauri::ipc::Request<'_>, state: State<'_, AppState>) -> AppResult<OcrResult> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err(AppError::Ocr("ожидались сырые байты кадра".into()));
    };
    let header = |k: &str| request.headers().get(k).and_then(|v| v.to_str().ok()).map(str::to_owned);
    let width: u32 = header("x-width").and_then(|v| v.parse().ok()).ok_or_else(|| AppError::Ocr("нет x-width".into()))?;
    let height: u32 = header("x-height").and_then(|v| v.parse().ok()).ok_or_else(|| AppError::Ocr("нет x-height".into()))?;
    let force = header("x-force").as_deref() == Some("1");
    let ahead = header("x-ahead").as_deref() == Some("1");
    let s = state.settings.get();
    state.ocr.recognize(Frame { width, height, rgba: bytes }, &s.ocr.langs, s.ocr.ignore_bottom, force, ahead).await
}

/// Forgets the previous OCR frame.
#[tauri::command]
pub fn ocr_reset(state: State<'_, AppState>) {
    state.ocr.reset();
}

/// Translates texts with the local model.
///
/// # Arguments
/// * `texts` – source texts.
/// * `source` – `ja` or `en`.
#[tauri::command]
pub async fn translate_texts(state: State<'_, AppState>, texts: Vec<String>, source: String) -> AppResult<Vec<String>> {
    let cfg = state.settings.get().translator;
    if cfg.engine == "external" {
        state.translator.translate(&cfg, &texts, &source).await
    } else {
        state.builtin_mt.translate(texts, &source).await
    }
}

/// State of the built-in offline models (translators + cover depth + anime upscaler).
#[tauri::command]
pub fn mt_status(state: State<'_, AppState>) -> MtStatus {
    let root = state.builtin_mt.root();
    let models = crate::mt::models::status(root);
    let prefer_gpu = state.settings.get().parallax.prefer_gpu;
    MtStatus {
        ready: crate::mt::models::translator_ready(root),
        depth_ready: crate::mt::models::depth_ready(root),
        moge_ready: crate::mt::models::moge_ready(root),
        triposr_ready: crate::mt::models::triposr_ready(root),
        upscale_ready: crate::mt::models::upscale_ready(root),
        decide_ready: crate::mt::models::decide_ready(root),
        compute_backend: crate::parallax::compute_backend_label(prefer_gpu),
        models,
        downloading: state.mt_downloading.load(std::sync::atomic::Ordering::SeqCst),
    }
}

#[derive(Clone, Copy)]
enum DownloadKind {
    Translators,
    Depth,
    DepthMini,
    Moge,
    Triposr,
    Upscale,
    Decide,
}

/// Starts downloading the built-in translation models (`ja-en` + `en-ru`).
#[tauri::command]
pub async fn mt_download(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    spawn_model_download(&app, &state, DownloadKind::Translators)
}

/// Starts downloading the Depth Anything V2 FP32 model (~99 MB).
#[tauri::command]
pub async fn depth_download(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    spawn_model_download(&app, &state, DownloadKind::Depth)
}

/// Starts downloading the quantized FP16 mini 3D scene model (~49.6 MB).
#[tauri::command]
pub async fn depth_mini_download(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    spawn_model_download(&app, &state, DownloadKind::DepthMini)
}

/// Starts downloading Microsoft MoGe-2 Normal FP16 (~200 MB, metric 3D point cloud + normals).
#[tauri::command]
pub async fn moge_download(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    spawn_model_download(&app, &state, DownloadKind::Moge)
}

/// Starts downloading TripoSR (~1.6 GB, Triplane NeRF single-image 3D figure model).
#[tauri::command]
pub async fn triposr_download(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    spawn_model_download(&app, &state, DownloadKind::Triposr)
}

/// Starts downloading the compact Real-ESRGAN AnimeVideo-v3 super-resolution model (~2.5 MB).
#[tauri::command]
pub async fn upscale_download(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    spawn_model_download(&app, &state, DownloadKind::Upscale)
}

/// Starts downloading the D3-Edge (`vllm-sr/d3-edge`) multimodal decision model.
#[tauri::command]
pub async fn decide_download(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    spawn_model_download(&app, &state, DownloadKind::Decide)
}

/// Shared background downloader for offline ML models (`models://progress` & `models://error`).
fn spawn_model_download(app: &AppHandle, state: &State<'_, AppState>, kind: DownloadKind) -> AppResult<()> {
    use std::sync::atomic::Ordering;
    if state.mt_downloading.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let root = state.builtin_mt.root().to_path_buf();
    let http = state.media.http().clone();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let sink = TauriSink(app.clone());
        let report = |p| sink.emit_json("models://progress", serde_json::to_value(&p).unwrap_or_default());
        let r = match kind {
            DownloadKind::Translators => crate::mt::models::download_translators(&root, &http, report).await,
            DownloadKind::Depth => crate::mt::models::download_depth(&root, &http, report).await,
            DownloadKind::DepthMini => crate::mt::models::download_depth_mini(&root, &http, report).await,
            DownloadKind::Moge => crate::mt::models::download_moge(&root, &http, report).await,
            DownloadKind::Triposr => crate::mt::models::download_triposr(&root, &http, report).await,
            DownloadKind::Upscale => crate::mt::models::download_upscale(&root, &http, report).await,
            DownloadKind::Decide => crate::mt::models::download_decide(&root, &http, report).await,
        };
        if let Err(e) = r {
            sink.emit_json("models://error", serde_json::json!({ "message": e.to_string() }));
        }
        if let Some(st) = app.try_state::<AppState>() {
            st.mt_downloading.store(false, Ordering::SeqCst);
        }
    });
    Ok(())
}

/// Checks the local model server (`config` overrides the saved settings, for the "Test" button).
#[tauri::command]
pub async fn translator_status(state: State<'_, AppState>, config: Option<TranslatorConfig>) -> AppResult<TranslatorStatus> {
    let cfg = config.unwrap_or_else(|| state.settings.get().translator);
    Ok(state.translator.status(&cfg).await)
}

// ───────────────────────────── history / misc ─────────────────────────────

/// Comments of a title or an episode.
///
/// # Arguments
/// * `post_id` - title id or episode id.
/// * `post_type` - "anime" or "episodes".
/// * `page` - 1-based page.
/// * `sort` - "best" or "new".
#[tauri::command]
pub async fn api_comments(state: State<'_, AppState>, post_id: i64, post_type: String, page: u32, sort: String) -> AppResult<CommentsPage> {
    state.api.comments(post_id, &post_type, page, &sort).await
}

/// Adds a checkpoint.
#[tauri::command]
pub fn checkpoint_add(state: State<'_, AppState>, checkpoint: Checkpoint) -> AppResult<Checkpoint> {
    state.checkpoints.add(checkpoint)
}

/// Lists checkpoints (optionally of one title).
#[tauri::command]
pub fn checkpoint_list(state: State<'_, AppState>, anime_id: Option<i64>) -> Vec<Checkpoint> {
    state.checkpoints.list(anime_id)
}

/// Removes a checkpoint.
#[tauri::command]
pub fn checkpoint_remove(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.checkpoints.remove(&id)
}

/// Saves an episode thumbnail (binary JPEG body, episode id in `x-episode`).
#[tauri::command]
pub fn thumb_save(request: tauri::ipc::Request<'_>, state: State<'_, AppState>) -> AppResult<()> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err(AppError::Other("ожидались байты JPEG".into()));
    };
    let id: i64 = request.headers().get("x-episode").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()).ok_or_else(|| AppError::Other("нет x-episode".into()))?;
    state.media.save_thumb(id, bytes)
}

/// Episodes (of `ids`) that already have thumbnails.
#[tauri::command]
pub fn thumbs_existing(state: State<'_, AppState>, ids: Vec<i64>) -> Vec<i64> {
    state.media.existing_thumbs(&ids)
}

/// URL prefix of thumbnails.
#[tauri::command]
pub fn thumb_base(state: State<'_, AppState>) -> AppResult<String> {
    state.media.thumb_base().ok_or_else(|| AppError::Other("сервер не запущен".into()))
}

/// Writes a line from the webview into the dev log (stderr); used for diagnosing runtime state.
/// * `message` – text, truncated to 4000 chars.
#[tauri::command]
pub fn debug_log(message: String) {
    let m: String = message.chars().take(4000).collect();
    eprintln!("[webview] {m}");
}

/// Downloads a subtitle file (VTT/ASS) of a player as text.
///
/// # Arguments
/// * `url` - subtitle URL from the episode's player (validated host).
#[tauri::command]
pub async fn subtitle_fetch(state: State<'_, AppState>, url: String) -> AppResult<String> {
    let u = crate::clips::validate_subtitle_url(&url)?;
    let res = state.media.http().get(u.as_str()).header("User-Agent", crate::net::client::USER_AGENT).header("Referer", format!("{}/", crate::net::client::SITE_URL)).send().await?;
    if !res.status().is_success() {
        return Err(AppError::Http { status: res.status().as_u16(), message: "субтитры недоступны".into() });
    }
    let bytes = res.bytes().await?;
    // Strip a UTF-8 BOM; decode lossily (some files are not clean UTF-8).
    let b = bytes.strip_prefix(&[0xef, 0xbb, 0xbf][..]).unwrap_or(&bytes);
    Ok(String::from_utf8_lossy(b).into_owned())
}

/// Folder where clips are saved.
fn clips_root(state: &AppState) -> std::path::PathBuf {
    state.settings.get().clips.dir.map(std::path::PathBuf::from).unwrap_or_else(|| state.media.downloads_dir().join("Клипы"))
}

/// Saves a rendered clip (binary body, metadata JSON percent-encoded in `x-meta`).
#[tauri::command]
pub fn clip_save(request: tauri::ipc::Request<'_>, state: State<'_, AppState>) -> AppResult<ClipRecord> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err(AppError::Other("ожидались байты видео".into()));
    };
    let raw = request.headers().get("x-meta").and_then(|v| v.to_str().ok()).ok_or_else(|| AppError::Other("нет x-meta".into()))?;
    let json: String = url::form_urlencoded::parse(format!("m={raw}").as_bytes()).next().map(|(_, v)| v.into_owned()).unwrap_or_default();
    let meta: ClipMeta = serde_json::from_str(&json)?;
    state.clips.save(&clips_root(&state), meta, bytes)
}

/// Saved clips (optionally of one title).
#[tauri::command]
pub fn clips_list(state: State<'_, AppState>, anime_id: Option<i64>) -> Vec<ClipRecord> {
    state.clips.list(anime_id)
}

/// Removes a clip.
#[tauri::command]
pub fn clip_remove(state: State<'_, AppState>, id: String, delete_file: bool) -> AppResult<()> {
    state.clips.remove(&id, delete_file)
}

/// Local URL to play a saved clip.
#[tauri::command]
pub fn clip_url(state: State<'_, AppState>, id: String) -> AppResult<String> {
    let c = state.clips.get(&id).ok_or_else(|| AppError::Other("клип не найден".into()))?;
    state.media.register_file(&id, c.path.into()).ok_or_else(|| AppError::Other("сервер не запущен".into()))
}

/// Clips folder path.
#[tauri::command]
pub fn clips_dir(state: State<'_, AppState>) -> String {
    clips_root(&state).to_string_lossy().into_owned()
}

/// Saves a JPEG user image (moment snapshot / clip cover); kind and name in `x-kind` / `x-name`.
#[tauri::command]
pub fn user_image_save(request: tauri::ipc::Request<'_>, state: State<'_, AppState>) -> AppResult<()> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err(AppError::Other("ожидались байты JPEG".into()));
    };
    let h = |k: &str| request.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
    let (kind, name) = (h("x-kind"), h("x-name"));
    crate::clips::validate_user_image(&kind, &name)?;
    if bytes.len() > 2 * 1024 * 1024 || bytes.len() < 3 || bytes[..2] != [0xff, 0xd8] {
        return Err(AppError::Other("ожидался JPEG до 2 МБ".into()));
    }
    let path = state.media.user_image_path(&kind, &name);
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(path, bytes)?;
    Ok(())
}

/// URL prefix of user images (append `{kind}/{name}`).
#[tauri::command]
pub fn user_image_base(state: State<'_, AppState>) -> AppResult<String> {
    state.media.user_image_base().ok_or_else(|| AppError::Other("сервер не запущен".into()))
}

/// Saves playback progress.
#[tauri::command]
pub fn history_save(state: State<'_, AppState>, entry: WatchEntry) -> AppResult<()> {
    state.history.save(entry)
}

/// "Continue watching" list.
#[tauri::command]
pub fn history_recent(state: State<'_, AppState>, limit: usize) -> Vec<WatchEntry> {
    state.history.recent_titles(limit)
}

/// Every episode entry of the history (statistics page).
#[tauri::command]
pub fn history_all(state: State<'_, AppState>) -> Vec<WatchEntry> {
    state.history.all()
}

/// Progress of all episodes of a title.
#[tauri::command]
pub fn history_title(state: State<'_, AppState>, anime_id: i64) -> Vec<WatchEntry> {
    state.history.for_title(anime_id)
}

/// Removes a title from history.
#[tauri::command]
pub fn history_forget(state: State<'_, AppState>, anime_id: i64) -> AppResult<()> {
    state.history.forget_title(anime_id)
}

/// Saves a PNG screenshot (binary body, file name in `x-name`) to `<Pictures>/AniLib`.
///
/// # Returns
/// Absolute path of the saved file.
#[tauri::command]
pub async fn screenshot_save(app: AppHandle, request: tauri::ipc::Request<'_>) -> AppResult<String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err(AppError::Other("ожидались байты PNG".into()));
    };
    let name = request.headers().get("x-name").and_then(|v| v.to_str().ok()).unwrap_or("screenshot");
    let name = crate::media::downloads::sanitize_file_name(&urlencoding_decode(name));
    let dir = app.path().picture_dir().map_err(|e| AppError::Other(e.to_string()))?.join("AniLib");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{name}-{}.png", crate::auth::now_ms()));
    std::fs::write(&path, bytes)?;
    Ok(path.to_string_lossy().into_owned())
}

/// Decodes `%XX` sequences (headers must be ASCII, so the UI percent-encodes names).
fn urlencoding_decode(s: &str) -> String {
    url::form_urlencoded::parse(format!("x={s}").as_bytes()).next().map(|(_, v)| v.into_owned()).unwrap_or_default()
}

/// Opening marker of a title (frame fingerprints + length), if the user marked one.
///
/// # Arguments
/// * `anime_id` - title id.
#[tauri::command]
pub fn opening_get(state: State<'_, AppState>, anime_id: i64) -> Option<crate::openings::OpeningMark> {
    state.openings.get(anime_id)
}

/// Saves the opening marker of a title (validated: 5..300 s, 1..8 fingerprints of 144 bytes).
///
/// # Arguments
/// * `anime_id` - title id.
/// * `mark` - marker from the player.
#[tauri::command]
pub fn opening_set(state: State<'_, AppState>, anime_id: i64, mark: crate::openings::OpeningMark) -> AppResult<()> {
    state.openings.set(anime_id, mark)
}

/// Forgets the opening marker of a title.
///
/// # Arguments
/// * `anime_id` - title id.
#[tauri::command]
pub fn opening_remove(state: State<'_, AppState>, anime_id: i64) -> AppResult<()> {
    state.openings.remove(anime_id)
}
