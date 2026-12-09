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
/// [`AppError::Io`] if no local port can be bound.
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
    Router::new()
        .route("/{token}/a/{id}", get(stream_asset))
        .route("/{token}/d/{id}", get(serve_download))
        .route("/{token}/img", get(serve_image))
        .route("/{token}/thumb/{id}", get(serve_thumb))
        .route("/{token}/u/{kind}/{name}", get(serve_user_image))
        .route("/{token}/f/{id}", get(serve_registered))
        .layer(cors)
        .with_state(manager)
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
        let r = reqwest::Client::new().get(&s.stream_url).header("Origin", "http://tauri.localhost").send().await.expect("get");
        assert_eq!(r.headers().get("access-control-allow-origin").and_then(|v| v.to_str().ok()), Some("*"));
    }
}
