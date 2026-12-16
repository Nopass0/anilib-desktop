//! Local HTTP streaming server on `127.0.0.1:<random port>`.
//!
//! `<video>` needs an HTTP URL with Range support. Routes:
//! * `/{token}/a/{asset}` – chunked asset (downloads missing chunks on demand, parallel read-ahead);
//! * `/{token}/d/{id}`    – finished download file (offline playback).
//!
//! Responses carry `Access-Control-Allow-Origin: *` so the player can draw frames onto a canvas
//! (needed for OCR) without tainting it. The random `token` keeps other local apps out.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
#[cfg(feature = "offline-ai")]
use axum::routing::post;
use axum::Router;
use bytes::Bytes;
use rand::RngCore;
use tower::ServiceExt;
use tower_http::cors::{Any, CorsLayer};

use super::manager::{MediaManager, ServerInfo};
use super::range::{parse_range, ByteRange, RangeRequest};
use crate::error::AppResult;

/// Starts the server and registers its address in the manager.
///
/// # Arguments
/// * `manager` – media manager providing assets and downloads.
///
/// # Returns
/// Bound port and token.
///
/// # Errors
/// [`crate::error::AppError::Io`] if no local port can be bound.
pub async fn start(manager: Arc<MediaManager>) -> AppResult<ServerInfo> {
    let mut raw = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut raw);
    let token: String = raw.iter().map(|b| format!("{b:02x}")).collect();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let info = ServerInfo { port, token };
    manager.set_server(info.clone());
    let app = router(manager);
    tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, app).await {
            log::error!("media server stopped: {e}");
        }
    });
    Ok(info)
}

/// Builds the router (separate for tests).
pub fn router(manager: Arc<MediaManager>) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any)
        .expose_headers([header::CONTENT_RANGE, header::ACCEPT_RANGES, header::CONTENT_LENGTH]);
    let router = Router::new()
        .route("/{token}/a/{id}", get(stream_asset))
        .route("/{token}/d/{id}", get(serve_download))
        .route("/{token}/img", get(serve_image))
        .route("/{token}/thumb/{id}", get(serve_thumb))
        .route("/{token}/u/{kind}/{name}", get(serve_user_image))
        .route("/{token}/f/{id}", get(serve_registered));
    #[cfg(feature = "offline-ai")]
    let router = router
        .route("/{token}/depth", get(serve_depth))
        .route("/{token}/parallax", get(serve_parallax))
        .route("/{token}/parallax-thumb/{id}", get(serve_parallax_thumb))
        .route("/{token}/parallax-frame", post(serve_parallax_frame));
    router.layer(cors).with_state(manager)
}

/// Serves a user image (moment snapshot / clip cover).
async fn serve_user_image(State(m): State<Arc<MediaManager>>, Path((token, kind, name)): Path<(String, String, String)>) -> Response {
    if let Err(code) = check_token(&m, &token) {
        return code.into_response();
    }
    if crate::clips::validate_user_image(&kind, &name).is_err() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    match tokio::fs::read(m.user_image_path(&kind, &name)).await {
        Ok(b) => {
            let mut res = Response::new(Body::from(b));
            res.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("image/jpeg"));
            res
        }
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Serves a registered file (saved clips) with Range support.
async fn serve_registered(State(m): State<Arc<MediaManager>>, Path((token, id)): Path<(String, String)>, req: Request) -> Response {
    if let Err(code) = check_token(&m, &token) {
        return code.into_response();
    }
    let Some(path) = m.registered_file(&id) else { return StatusCode::NOT_FOUND.into_response() };
    let mime = if path.extension().is_some_and(|e| e == "webm") { "video/webm" } else { "video/mp4" };
    match tower_http::services::ServeFile::new_with_mime(path, &mime.parse().expect("static mime")).oneshot(req).await {
        Ok(r) => r.map(Body::new),
        Err(never) => match never {},
    }
}

/// Serves a cached episode thumbnail.
async fn serve_thumb(State(m): State<Arc<MediaManager>>, Path((token, id)): Path<(String, i64)>) -> Response {
    if let Err(code) = check_token(&m, &token) {
        return code.into_response();
    }
    match tokio::fs::read(m.thumb_dir().join(format!("{id}.jpg"))).await {
        Ok(b) => {
            let mut res = Response::new(Body::from(b));
            res.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("image/jpeg"));
            res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=86400"));
            res
        }
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Query of the stream route.
#[derive(Debug, Default, serde::Deserialize)]
struct StreamQuery {
    /// Read-ahead override in chunks.
    #[serde(default)]
    ra: Option<u64>,
}

/// Query of the image route.
#[derive(Debug, serde::Deserialize)]
struct ImageQuery {
    /// Remote image URL.
    u: String,
}

/// Query of the cover depth-map / `.anlp` parallax routes.
#[cfg(feature = "offline-ai")]
#[derive(Debug, Default, serde::Deserialize)]
struct DepthQuery {
    /// Remote cover URL (used on `/depth` and `/parallax`).
    #[serde(default)]
    u: String,
    /// When `true`, returns `204 No Content` immediately unless already cached on disk.
    #[serde(default)]
    only_cached: bool,
    /// Queue scheduling priority (`"high"` or `"low"`).
    #[serde(default)]
    priority: Option<String>,
    /// Upscale low-res anime art using `realesr-animevideov3` when installed.
    #[serde(default)]
    upscale: bool,
    /// Prefer GPU execution first (`true` by default).
    #[serde(default = "default_true")]
    prefer_gpu: bool,
    /// Active 3D render mode hint (`"moge3d"`, `"gsplat3d"`, `"figure3d"`, `"combo3d"`).
    #[serde(default)]
    mode: Option<String>,
}

#[cfg(feature = "offline-ai")]
fn default_true() -> bool {
    true
}

/// Serves a cached/proxied CDN image (see [`super::images`]).
async fn serve_image(State(m): State<Arc<MediaManager>>, Path(token): Path<String>, axum::extract::Query(q): axum::extract::Query<ImageQuery>) -> Response {
    if let Err(code) = check_token(&m, &token) {
        return code.into_response();
    }
    match super::images::fetch_cached(&m.image_dir(), m.http(), &q.u).await {
        Ok((bytes, mime)) => {
            let mut res = Response::new(Body::from(bytes));
            let h = res.headers_mut();
            h.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
            h.insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=604800, immutable"));
            res
        }
        Err(e) => {
            let status = match e {
                crate::error::AppError::Http { status, .. } => StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY),
                crate::error::AppError::Other(_) => StatusCode::BAD_REQUEST,
                _ => StatusCode::BAD_GATEWAY,
            };
            (status, e.to_string()).into_response()
        }
    }
}

/// Serves or computes a persistent grayscale PNG depth map for a cover URL (see [`crate::parallax`]).
///
/// * Cache hits return `200 OK` (`image/png`, `immutable`) in sub-millisecond time.
/// * Cache misses with `only_cached=true` or when the neural model is not installed return
///   `204 No Content` (`no-store`) so the UI falls back cleanly without DevTools 404 noise.
#[cfg(feature = "offline-ai")]
async fn serve_depth(State(m): State<Arc<MediaManager>>, Path(token): Path<String>, axum::extract::Query(q): axum::extract::Query<DepthQuery>) -> Response {
    if let Err(code) = check_token(&m, &token) {
        return code.into_response();
    }
    let url = match super::images::validate(&q.u) {
        Ok(u) => u,
        Err(e) => return (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    };
    let key = super::images::cache_key(url.as_str());
    let Some(svc) = m.depth_service() else {
        return no_content_no_store();
    };

    if let Some(png) = svc.read_cached(&key).await {
        return png_immutable_response(png);
    }
    if q.only_cached || !svc.model_installed() {
        return no_content_no_store();
    }

    let (cover_bytes, _) = match super::images::fetch_cached(&m.image_dir(), m.http(), url.as_str()).await {
        Ok(pair) => pair,
        Err(e) => return (StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
    };
    let priority = crate::parallax::Priority::from_query(q.priority.as_deref());
    match svc.get_or_compute(&key, cover_bytes, priority).await {
        Ok(png) => png_immutable_response(png),
        Err(e) => (StatusCode::UNPROCESSABLE_ENTITY, e.to_string()).into_response(),
    }
}

/// Serves or computes a compact persistent `.anlp` v2 parallax pack for a remote cover URL.
#[cfg(feature = "offline-ai")]
async fn serve_parallax(State(m): State<Arc<MediaManager>>, Path(token): Path<String>, axum::extract::Query(q): axum::extract::Query<DepthQuery>) -> Response {
    if let Err(code) = check_token(&m, &token) {
        return code.into_response();
    }
    let url = match super::images::validate(&q.u) {
        Ok(u) => u,
        Err(e) => return (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    };
    let key = super::images::cache_key(url.as_str());
    let Some(svc) = m.depth_service() else {
        return no_content_no_store();
    };

    let priority = crate::parallax::Priority::from_query(q.priority.as_deref());
    let want_figure = q.mode.as_deref() == Some("figure3d") && priority == crate::parallax::Priority::High;
    if let Some(pack) = svc.read_cached_pack(&key, q.upscale, want_figure).await {
        return pack_immutable_response(pack);
    }
    if q.only_cached || !svc.model_installed() {
        return no_content_no_store();
    }

    let (cover_bytes, _) = match super::images::fetch_cached(&m.image_dir(), m.http(), url.as_str()).await {
        Ok(pair) => pair,
        Err(e) => return (StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
    };
    let opts = crate::parallax::PackOptions {
        upscale: q.upscale,
        prefer_gpu: q.prefer_gpu,
        persist: true,
        figure_3d: want_figure,
        high_priority: priority == crate::parallax::Priority::High,
    };
    match svc.get_or_compute_pack(&key, cover_bytes, priority, opts).await {
        Ok(pack) => pack_immutable_response(pack),
        Err(e) => (StatusCode::UNPROCESSABLE_ENTITY, e.to_string()).into_response(),
    }
}

/// Serves or computes a persistent `.anlp` v2 parallax pack for a cached episode thumbnail (`/{token}/parallax-thumb/{id}`).
#[cfg(feature = "offline-ai")]
async fn serve_parallax_thumb(
    State(m): State<Arc<MediaManager>>,
    Path((token, id)): Path<(String, i64)>,
    axum::extract::Query(q): axum::extract::Query<DepthQuery>,
) -> Response {
    if let Err(code) = check_token(&m, &token) {
        return code.into_response();
    }
    let Some(svc) = m.depth_service() else {
        return no_content_no_store();
    };
    let key = format!("thumb_{id}");
    if let Some(pack) = svc.read_cached_pack(&key, q.upscale, false).await {
        return pack_immutable_response(pack);
    }
    if q.only_cached || !svc.model_installed() {
        return no_content_no_store();
    }

    let Ok(jpeg) = tokio::fs::read(m.thumb_dir().join(format!("{id}.jpg"))).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let priority = crate::parallax::Priority::from_query(q.priority.as_deref());
    let opts = crate::parallax::PackOptions {
        upscale: q.upscale,
        prefer_gpu: q.prefer_gpu,
        persist: true,
        figure_3d: false,
        high_priority: priority == crate::parallax::Priority::High,
    };
    match svc.get_or_compute_pack(&key, Bytes::from(jpeg), priority, opts).await {
        Ok(pack) => pack_immutable_response(pack),
        Err(e) => (StatusCode::UNPROCESSABLE_ENTITY, e.to_string()).into_response(),
    }
}

/// Computes an ephemeral `.anlp` v2 parallax pack for a paused `<video>` frame (`POST /{token}/parallax-frame`).
#[cfg(feature = "offline-ai")]
async fn serve_parallax_frame(
    State(m): State<Arc<MediaManager>>,
    Path(token): Path<String>,
    axum::extract::Query(q): axum::extract::Query<DepthQuery>,
    body: Bytes,
) -> Response {
    if let Err(code) = check_token(&m, &token) {
        return code.into_response();
    }
    if body.is_empty() || body.len() > 8 * 1024 * 1024 {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(svc) = m.depth_service() else {
        return no_content_no_store();
    };
    if !svc.model_installed() {
        return no_content_no_store();
    }
    let key = format!("frame_{}", crate::media::asset::asset_id(&String::from_utf8_lossy(&body[..body.len().min(512)])));
    // Use full content hash for exact paused frame identity.
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(&body);
    let exact_key: String = hasher.finalize().iter().take(16).map(|b| format!("{b:02x}")).collect();
    let _ = key;

    let opts = crate::parallax::PackOptions { upscale: false, prefer_gpu: q.prefer_gpu, persist: false, figure_3d: false, high_priority: true };
    match svc.get_or_compute_pack(&format!("frame_{exact_key}"), body, crate::parallax::Priority::High, opts).await {
        Ok(pack) => {
            let mut res = Response::new(Body::from(pack));
            let h = res.headers_mut();
            h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"));
            h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            res
        }
        Err(e) => (StatusCode::UNPROCESSABLE_ENTITY, e.to_string()).into_response(),
    }
}

/// Builds a `200 OK` immutable `.anlp` binary pack response.
#[cfg(feature = "offline-ai")]
fn pack_immutable_response(pack: Bytes) -> Response {
    let mut res = Response::new(Body::from(pack));
    let h = res.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=2592000, immutable"));
    res
}

/// Builds a `200 OK` immutable PNG response.
#[cfg(feature = "offline-ai")]
fn png_immutable_response(png: Bytes) -> Response {
    let mut res = Response::new(Body::from(png));
    let h = res.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/png"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=604800, immutable"));
    res
}

/// Builds a `204 No Content` response that is never cached by the browser.
#[cfg(feature = "offline-ai")]
fn no_content_no_store() -> Response {
    let mut res = StatusCode::NO_CONTENT.into_response();
    res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

/// Returns `Err(404)` unless `token` matches the server secret.
fn check_token(m: &MediaManager, token: &str) -> Result<(), StatusCode> {
    match m.server() {
        Some(s) if s.token == token => Ok(()),
        _ => Err(StatusCode::NOT_FOUND),
    }
}

/// Streams a chunked asset honouring `Range`.
///
/// How it works: the requested range is split at chunk boundaries; each piece is produced by
/// [`super::asset::Asset::read`], which waits for that chunk (downloading it if needed) and keeps
/// `readahead` following chunks downloading in parallel. The body is a lazy stream, so a seek
/// (which makes the browser drop the connection) stops reading immediately.
async fn stream_asset(
    State(m): State<Arc<MediaManager>>,
    Path((token, id)): Path<(String, String)>,
    axum::extract::Query(sq): axum::extract::Query<StreamQuery>,
    headers: HeaderMap,
) -> Response {
    if let Err(code) = check_token(&m, &token) {
        return code.into_response();
    }
    let Some(asset) = m.asset(&id) else { return StatusCode::NOT_FOUND.into_response() };
    let total = asset.total();
    let (status, range) = match parse_range(headers.get(header::RANGE).and_then(|v| v.to_str().ok()), total) {
        RangeRequest::Full => (StatusCode::OK, ByteRange { start: 0, end: total.saturating_sub(1) }),
        RangeRequest::Partial(r) => (StatusCode::PARTIAL_CONTENT, r),
        RangeRequest::Unsatisfiable => {
            return (StatusCode::RANGE_NOT_SATISFIABLE, [(header::CONTENT_RANGE, format!("bytes */{total}"))]).into_response();
        }
    };
    // `?ra=0` (thumbnails, seek previews) disables read-ahead; it can never exceed the tuning.
    let readahead = sq.ra.map_or(m.tuning().readahead_chunks, |r| r.min(m.tuning().readahead_chunks));
    let chunk = asset.chunk_size();
    let end = range.end;
    let stream = futures_util::stream::unfold(Some(range.start), move |pos| {
        let asset = asset.clone();
        async move {
            let pos = pos?;
            if pos > end {
                return None;
            }
            let piece_end = ((pos / chunk + 1) * chunk - 1).min(end);
            match asset.read(ByteRange { start: pos, end: piece_end }, readahead).await {
                Ok(b) => Some((Ok::<Bytes, std::io::Error>(b), Some(piece_end + 1))),
                Err(e) => Some((Err(std::io::Error::other(e.to_string())), None)),
            }
        }
    });
    let mut res = Response::new(Body::from_stream(stream));
    *res.status_mut() = status;
    let h = res.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("video/mp4"));
    h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if let Ok(v) = HeaderValue::from_str(&range.len().to_string()) {
        h.insert(header::CONTENT_LENGTH, v);
    }
    if status == StatusCode::PARTIAL_CONTENT {
        if let Ok(v) = HeaderValue::from_str(&format!("bytes {}-{}/{}", range.start, range.end, total)) {
            h.insert(header::CONTENT_RANGE, v);
        }
    }
    res
}

/// Serves a finished download with full Range support (tower-http `ServeFile`).
async fn serve_download(State(m): State<Arc<MediaManager>>, Path((token, id)): Path<(String, String)>, req: Request) -> Response {
    if let Err(code) = check_token(&m, &token) {
        return code.into_response();
    }
    let Some(path) = m.download_file(&id) else { return StatusCode::NOT_FOUND.into_response() };
    match tower_http::services::ServeFile::new_with_mime(path, &"video/mp4".parse().expect("static mime")).oneshot(req).await {
        Ok(r) => r.map(Body::new),
        // `ServeFile` is infallible; this arm can never run.
        Err(never) => match never {},
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::NullSink;
    use crate::media::asset::tests::{payload, spawn_cdn};
    use crate::media::manager::MediaTuning;

    #[tokio::test]
    async fn serves_ranges_through_the_proxy_with_cors() {
        let body = payload(3 * 1024 * 1024 + 123);
        let (cdn, _) = spawn_cdn(body.clone()).await;
        let dir = tempfile::tempdir().expect("tmp");
        let m = MediaManager::new(dir.path().join("c"), dir.path().join("d"), &dir.path().join("i.json"), MediaTuning::default(), Arc::new(NullSink));
        let info = start(m.clone()).await.expect("start");
        let s = m.open_stream(&cdn, false).await.expect("open");
        assert!(s.stream_url.contains(&info.token));
        let light = m.open_stream(&cdn, true).await.expect("light");
        assert!(light.stream_url.ends_with("?ra=0"));
        let r0 = reqwest::get(&light.stream_url).await.expect("get");
        assert_eq!(r0.status(), 200);

        let client = reqwest::Client::new();
        let r = client.get(&s.stream_url).header("Range", "bytes=2097000-2097300").send().await.expect("get");
        assert_eq!(r.status(), 206);
        assert_eq!(r.headers().get("content-range").and_then(|v| v.to_str().ok()), Some(format!("bytes 2097000-2097300/{}", body.len()).as_str()));
        let got = r.bytes().await.expect("body");
        assert_eq!(&got[..], &body[2_097_000..=2_097_300], "range spanning a chunk boundary");

        let full = client.get(&s.stream_url).send().await.expect("full");
        assert_eq!(full.status(), 200);
        assert_eq!(full.bytes().await.expect("body").len(), body.len());

        let bad = client.get(s.stream_url.replace(&info.token, "wrong")).send().await.expect("bad");
        assert_eq!(bad.status(), 404);
    }

    #[tokio::test]
    async fn cors_header_is_present_for_cross_origin_requests() {
        let (cdn, _) = spawn_cdn(payload(1000)).await;
        let dir = tempfile::tempdir().expect("tmp");
        let m = MediaManager::new(dir.path().join("c"), dir.path().join("d"), &dir.path().join("i.json"), MediaTuning::default(), Arc::new(NullSink));
        start(m.clone()).await.expect("start");
        let s = m.open_stream(&cdn, false).await.expect("open");
        let r = reqwest::Client::new().get(&s.stream_url).header("Origin", "http://fixture.invalid").send().await.expect("get");
        assert_eq!(r.headers().get("access-control-allow-origin").and_then(|v| v.to_str().ok()), Some("*"));
    }


}
