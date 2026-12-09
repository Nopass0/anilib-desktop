//! HTTP client for `api.cdnlibs.org`: headers, auth, caching, adaptive throttling, retries,
//! automatic token refresh and error mapping.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use reqwest::{Method, StatusCode};
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::cache::{CacheLookup, ResponseCache};
use super::limiter::{backoff_delay, AdaptiveLimiter, LimiterConfig};
use super::query::Query;
use crate::auth::{now_ms, Token, TokenStore, OAUTH_CLIENT_ID};
use crate::error::{AppError, AppResult};

/// Default API root.
pub const API_BASE: &str = "https://api.cdnlibs.org/api";
/// Website origin used for `Origin`/`Referer`.
pub const SITE_URL: &str = "https://v5.animelib.org";
/// `Site-Id` of the anime site.
pub const SITE_ID: &str = "5";
/// One stable, realistic desktop User-Agent (the anti-bot proxy rejects empty/unknown ones).
pub const USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/141.0.0.0 Safari/537.36 AniLibDesktop/0.1";

/// How long a GET response may be reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CachePolicy {
    /// Always hit the network (still coalesces identical concurrent requests).
    NoStore,
    /// Reuse for the given duration.
    Ttl(Duration),
}

/// Configuration of [`ApiClient`] (overridable in tests).
#[derive(Debug, Clone)]
pub struct ApiConfig {
    /// API root without trailing slash.
    pub base_url: String,
    /// Retries on 429 / 5xx / network failures.
    pub retries: u32,
    /// First backoff delay.
    pub backoff_base: Duration,
    /// Per-request timeout.
    pub timeout: Duration,
    /// Limiter settings.
    pub limiter: LimiterConfig,
}

impl Default for ApiConfig {
    /// Production defaults.
    fn default() -> Self {
        Self {
            base_url: API_BASE.into(),
            retries: 5,
            backoff_base: Duration::from_millis(600),
            timeout: Duration::from_secs(25),
            limiter: LimiterConfig::default(),
        }
    }
}

/// Generic API envelope `{ data, meta?, links? }`.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct Envelope<T> {
    /// Payload.
    pub data: T,
    /// Pagination meta.
    #[serde(default)]
    pub meta: Option<Value>,
    /// Pagination links.
    #[serde(default)]
    pub links: Option<Value>,
}

/// Threshold above which JSON payloads are parsed on Tokio's blocking thread pool.
const PARALLEL_JSON_THRESHOLD: usize = 16 * 1024;

/// Parses an API JSON body, offloading large responses onto the blocking worker pool.
async fn parse_envelope<T: DeserializeOwned + Send + 'static>(path: &str, body: Arc<str>) -> AppResult<Envelope<T>> {
    if body.len() >= PARALLEL_JSON_THRESHOLD {
        let p = path.to_owned();
        tokio::task::spawn_blocking(move || serde_json::from_str::<Envelope<T>>(&body).map_err(|e| AppError::Parse(format!("{p}: {e}"))))
            .await
            .map_err(|e| AppError::Other(format!("ошибка многопоточного разбора JSON: {e}")))?
    } else {
        serde_json::from_str::<Envelope<T>>(&body).map_err(|e| AppError::Parse(format!("{path}: {e}")))
    }
}

/// Shared API client (cheap to clone via internal `Arc`).
#[derive(Debug, Clone)]
pub struct ApiClient {
    http: reqwest::Client,
    cfg: Arc<ApiConfig>,
    limiter: Arc<AdaptiveLimiter>,
    cache: Arc<ResponseCache>,
    tokens: Arc<TokenStore>,
    refresh_lock: Arc<tokio::sync::Mutex<()>>,
}

impl ApiClient {
    /// Creates an in-memory cached client.
    pub fn new(cfg: ApiConfig, tokens: Arc<TokenStore>) -> AppResult<Self> {
        Self::new_with_cache_dir(cfg, tokens, None)
    }

    /// Creates a client with optional persistent disk SWR cache in `disk_cache`.
    pub fn new_with_cache_dir(cfg: ApiConfig, tokens: Arc<TokenStore>, disk_cache: Option<PathBuf>) -> AppResult<Self> {
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(cfg.timeout)
            .connect_timeout(Duration::from_secs(6))
            .tcp_nodelay(true)
            .pool_max_idle_per_host(16)
            .pool_idle_timeout(Duration::from_secs(90))
            .build()?;
        let cache = match disk_cache {
            Some(dir) => ResponseCache::with_disk_cache(512, dir),
            None => ResponseCache::new(512),
        };
        Ok(Self {
            limiter: Arc::new(AdaptiveLimiter::new(cfg.limiter)),
            cache: Arc::new(cache),
            http,
            cfg: Arc::new(cfg),
            tokens,
            refresh_lock: Arc::new(tokio::sync::Mutex::new(())),
        })
    }

    /// Token store (for auth commands).
    pub fn tokens(&self) -> &Arc<TokenStore> {
        &self.tokens
    }

    /// Response cache (for invalidation after mutations).
    pub fn cache(&self) -> &ResponseCache {
        &self.cache
    }

    /// Underlying reqwest client (re-used by the auth flow).
    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    /// Full URL for `path` + `query`.
    ///
    /// # Arguments
    /// * `path` – path starting with `/`.
    /// * `query` – query parameters.
    pub fn url(&self, path: &str, query: &Query) -> String {
        let qs = query.encode();
        if qs.is_empty() {
            format!("{}{}", self.cfg.base_url, path)
        } else {
            format!("{}{}?{}", self.cfg.base_url, path, qs)
        }
    }

    /// GET and decode `{ data: T, … }`.
    ///
    /// # Arguments
    /// * `path` – API path, e.g. `/anime`.
    /// * `query` – query parameters.
    /// * `policy` – caching policy.
    ///
    /// # Returns
    /// Decoded envelope.
    ///
    /// # Errors
    /// Any [`AppError`] from the transport, or [`AppError::Parse`] when the shape does not match.
    pub async fn get<T: DeserializeOwned + Send + 'static>(&self, path: &str, query: &Query, policy: CachePolicy) -> AppResult<Envelope<T>> {
        let url = self.url(path, query);
        // Only public responses may enter a persistent cache. Freeze this request as anonymous
        // even if another part of the client signs in while it is waiting on the network.
        if self.tokens.get().is_some() {
            let body = self.send(Method::GET, &url, None, true).await?;
            return parse_envelope(path, Arc::from(body)).await;
        }
        let key = format!("{url}#public");
        let ttl = match policy {
            CachePolicy::NoStore => Duration::ZERO,
            CachePolicy::Ttl(d) => d,
        };
        if !ttl.is_zero() {
            match self.cache.lookup_swr(&key, Duration::from_secs(24 * 3600)).await {
                CacheLookup::Fresh(body) => return parse_envelope(path, body).await,
                CacheLookup::Stale(body) => {
                    if let Some(guard) = self.cache.try_begin_revalidate(&key) {
                        let bg = self.clone();
                        let bg_key = key.clone();
                        let bg_url = url.clone();
                        tokio::spawn(async move {
                            let _g = guard;
                            if let Ok(fresh) = bg.send(Method::GET, &bg_url, None, false).await {
                                bg.cache.put(&bg_key, Arc::from(fresh), ttl);
                            }
                        });
                    }
                    return parse_envelope(path, body).await;
                }
                CacheLookup::Miss => {}
            }
        }
        let body = self.cache.get_or_fetch(&key, ttl, || async { self.send(Method::GET, &url, None, false).await.map(Arc::from) }).await?;
        parse_envelope(path, body).await
    }

    /// Sends a JSON mutation (POST/PUT/DELETE) and returns the raw JSON response.
    ///
    /// # Arguments
    /// * `method` – HTTP method.
    /// * `path` – API path.
    /// * `query` – query parameters.
    /// * `body` – optional JSON body.
    pub async fn mutate(&self, method: Method, path: &str, query: &Query, body: Option<Value>) -> AppResult<Value> {
        let url = self.url(path, query);
        let text = self.send(method, &url, body, true).await?;
        if text.trim().is_empty() {
            return Ok(Value::Null);
        }
        Ok(serde_json::from_str(&text).unwrap_or(Value::String(text)))
    }

    /// Core request loop with limiter, retries and token refresh.
    ///
    /// How it works:
    /// 1. Refresh the token proactively when it is about to expire.
    /// 2. Wait for the limiter (concurrency + spacing).
    /// 3. On 429: tell the limiter (honours `Retry-After`), wait and retry.
    /// 4. On 5xx / network error: jittered exponential backoff and retry.
    /// 5. On 401: refresh once and retry.
    async fn send(&self, method: Method, url: &str, body: Option<Value>, use_auth: bool) -> AppResult<String> {
        let mut refreshed = false;
        let mut attempt: u32 = 0;
        loop {
            if use_auth && !refreshed {
                if let Some(t) = self.tokens.get() {
                    if t.is_expired(now_ms(), 60_000) && !t.refresh_token.is_empty() {
                        self.refresh_token().await?;
                        refreshed = true;
                    }
                }
            }
            let permit = self.limiter.acquire().await;
            let mut req = self
                .http
                .request(method.clone(), url)
                .header("Site-Id", SITE_ID)
                .header("Accept", "application/json")
                .header("Origin", SITE_URL)
                .header("Referer", format!("{SITE_URL}/"));
            if use_auth {
                if let Some(t) = self.tokens.get() {
                    req = req.bearer_auth(&t.access_token);
                }
            }
            if let Some(b) = &body {
                req = req.json(b);
            }
            let result = req.send().await;
            drop(permit);

            let res = match result {
                Ok(r) => r,
                Err(e) => {
                    if attempt < self.cfg.retries {
                        tokio::time::sleep(self.backoff(attempt)).await;
                        attempt += 1;
                        continue;
                    }
                    return Err(AppError::Network(e.to_string()));
                }
            };
            let status = res.status();
            let retry_after = parse_retry_after(res.headers().get("retry-after").and_then(|v| v.to_str().ok()));
            let text = res.text().await.unwrap_or_default();

            if status.is_success() {
                self.limiter.on_success();
                return Ok(text);
            }
            if status == StatusCode::TOO_MANY_REQUESTS && attempt < self.cfg.retries {
                let pause = self.limiter.on_throttled(retry_after);
                tokio::time::sleep(pause.max(self.backoff(attempt))).await;
                attempt += 1;
                continue;
            }
            if status.is_server_error() && attempt < self.cfg.retries {
                tokio::time::sleep(self.backoff(attempt)).await;
                attempt += 1;
                continue;
            }
            if use_auth && status == StatusCode::UNAUTHORIZED && !refreshed && self.tokens.get().is_some_and(|t| !t.refresh_token.is_empty()) {
                self.refresh_token().await?;
                refreshed = true;
                continue;
            }
            return Err(map_error(status, &text));
        }
    }

    /// Jittered backoff for `attempt`.
    fn backoff(&self, attempt: u32) -> Duration {
        backoff_delay(attempt, self.cfg.backoff_base, Duration::from_secs(20), rand::random::<f64>())
    }

    /// Exchanges the refresh token for a new pair (concurrent callers share one refresh).
    ///
    /// # Errors
    /// [`AppError::Auth`] when the server rejects the refresh token (the user must log in again).
    pub async fn refresh_token(&self) -> AppResult<()> {
        let _guard = self.refresh_lock.lock().await;
        let Some(old) = self.tokens.get() else { return Err(AppError::Auth("нет токена".into())) };
        // Another task may have refreshed while we waited for the lock.
        if !old.is_expired(now_ms(), 60_000) && old.timestamp > now_ms() - 5_000 {
            return Ok(());
        }
        let body = serde_json::json!({
            "grant_type": "refresh_token",
            "client_id": OAUTH_CLIENT_ID,
            "refresh_token": old.refresh_token,
            "scope": "",
        });
        // A rejected refresh token means the session is over: log out locally.
        let token = self.token_request(body).await.inspect_err(|_| {
            let _ = self.tokens.set(None);
        })?;
        let token = Token { refresh_token: if token.refresh_token.is_empty() { old.refresh_token } else { token.refresh_token }, ..token };
        self.tokens.set(Some(token))?;
        self.cache.clear();
        Ok(())
    }

    /// POSTs to `/auth/oauth/token` and parses the token pair.
    ///
    /// # Arguments
    /// * `body` – grant parameters (`authorization_code` or `refresh_token`).
    ///
    /// # Errors
    /// [`AppError::Auth`] on any non-success response.
    pub async fn token_request(&self, body: Value) -> AppResult<Token> {
        let res = self
            .http
            .post(format!("{}/auth/oauth/token", self.cfg.base_url))
            .header("Site-Id", SITE_ID)
            .header("Accept", "application/json")
            .header("Origin", SITE_URL)
            .header("Referer", format!("{SITE_URL}/"))
            .json(&body)
            .send()
            .await?;
        let status = res.status();
        let v: Value = res.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            return Err(AppError::Auth(format!("сервер авторизации ответил {status}")));
        }
        let mut t = crate::auth::parse_token(&v).map_err(|_| AppError::Auth("в ответе нет токена".into()))?;
        t.timestamp = now_ms();
        Ok(t)
    }
}

/// Parses a `Retry-After` header given in seconds.
///
/// # Arguments
/// * `v` – raw header value.
///
/// # Returns
/// The delay, or `None` when missing/unparsable (HTTP-date form is ignored).
pub fn parse_retry_after(v: Option<&str>) -> Option<Duration> {
    v?.trim().parse::<f64>().ok().filter(|s| *s >= 0.0).map(Duration::from_secs_f64)
}

/// Maps a failed response to an [`AppError`].
///
/// # Arguments
/// * `status` – HTTP status.
/// * `text` – response body (JSON or HTML).
pub fn map_error(status: StatusCode, text: &str) -> AppError {
    let json: Option<Value> = serde_json::from_str(text).ok();
    let message = json
        .as_ref()
        .and_then(|j| {
            j.pointer("/data/toast/message")
                .or_else(|| j.get("message"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| status.canonical_reason().unwrap_or("error").to_owned());
    if status == StatusCode::FORBIDDEN && json.is_none() && text.contains('<') {
        return AppError::Blocked;
    }
    if status == StatusCode::UNAUTHORIZED {
        return AppError::Auth(message);
    }
    AppError::Http { status: status.as_u16(), message }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::extract::State;
    use axum::http::HeaderMap;
    use axum::routing::get;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn retry_after_parsing() {
        assert_eq!(parse_retry_after(Some("2")), Some(Duration::from_secs(2)));
        assert_eq!(parse_retry_after(Some(" 0.5 ")), Some(Duration::from_millis(500)));
        assert_eq!(parse_retry_after(Some("Wed, 21 Oct 2015 07:28:00 GMT")), None);
        assert_eq!(parse_retry_after(None), None);
    }

    #[test]
    fn maps_errors() {
        assert_eq!(map_error(StatusCode::FORBIDDEN, "<html>ddos</html>"), AppError::Blocked);
        assert!(matches!(map_error(StatusCode::UNAUTHORIZED, "{\"message\":\"x\"}"), AppError::Auth(m) if m == "x"));
        assert!(matches!(
            map_error(StatusCode::UNPROCESSABLE_ENTITY, "{\"data\":{\"toast\":{\"message\":\"bad\"}}}"),
            AppError::Http { status: 422, message } if message == "bad"
        ));
    }

    #[tokio::test]
    async fn disk_cache_never_reuses_authenticated_responses() {
        let hits = Arc::new(AtomicUsize::new(0));
        let app = axum::Router::new()
            .route(
                "/thing",
                get(|State(hits): State<Arc<AtomicUsize>>, headers: HeaderMap| async move {
                    assert_eq!(headers["origin"], "https://v5.animelib.org");
                    let id = hits.fetch_add(1, Ordering::SeqCst);
                    if id == 0 {
                        assert!(!headers.contains_key("authorization"));
                    } else {
                        assert!(headers.contains_key("authorization"));
                    }
                    axum::Json(serde_json::json!({ "data": id }))
                }),
            )
            .with_state(hits.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let serve = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let disk = tempfile::tempdir().unwrap();
        let tokens = Arc::new(TokenStore::memory(None));
        let client = ApiClient::new_with_cache_dir(
            ApiConfig { base_url, ..ApiConfig::default() },
            tokens.clone(),
            Some(disk.path().into()),
        ).unwrap();
        let policy = CachePolicy::Ttl(Duration::from_secs(60));
        let q = Query::new();

        let guest = client.get::<usize>("/thing", &q, policy).await.unwrap();
        assert_eq!(guest.data, 0);
        for (idx, access_token) in ["fixture-account-a", "fixture-account-b"].into_iter().enumerate() {
            tokens.set(Some(Token {
                token_type: "Bearer".into(),
                expires_in: 0,
                access_token: access_token.into(),
                refresh_token: String::new(),
                timestamp: now_ms(),
            })).unwrap();
            let reply = client.get::<usize>("/thing", &q, policy).await.unwrap();
            assert_eq!(reply.data, idx + 1);
        }
        tokens.set(None).unwrap();
        let guest = client.get::<usize>("/thing", &q, policy).await.unwrap();
        assert_eq!(guest.data, 0);
        assert_eq!(hits.load(Ordering::SeqCst), 3);
        serve.abort();
    }

    /// Spawns a mock API that answers 429 twice, then `{data: 42}`; checks headers.
    async fn spawn_mock() -> (String, Arc<AtomicUsize>) {
        let hits = Arc::new(AtomicUsize::new(0));
        let app = axum::Router::new()
            .route(
                "/api/thing",
                get(|State(h): State<Arc<AtomicUsize>>, headers: HeaderMap| async move {
                    assert_eq!(headers.get("site-id").and_then(|v| v.to_str().ok()), Some("5"));
                    let n = h.fetch_add(1, Ordering::SeqCst);
                    if n < 2 {
                        (StatusCode::TOO_MANY_REQUESTS, [("retry-after", "0")], "{}".to_string())
                    } else {
                        (StatusCode::OK, [("retry-after", "0")], "{\"data\":42}".to_string())
                    }
                }),
            )
            .with_state(hits.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (format!("http://{addr}/api"), hits)
    }

    fn test_client(base: String) -> ApiClient {
        let cfg = ApiConfig {
            base_url: base,
            retries: 3,
            backoff_base: Duration::from_millis(1),
            timeout: Duration::from_secs(5),
            limiter: LimiterConfig { min_interval: Duration::from_millis(1), max_interval: Duration::from_millis(5), max_concurrency: 2 },
        };
        ApiClient::new(cfg, Arc::new(TokenStore::memory(None))).expect("client")
    }

    #[tokio::test]
    async fn retries_429_then_caches() {
        let (base, hits) = spawn_mock().await;
        let c = test_client(base);
        let q = Query::new();
        let v: Envelope<i32> = c.get("/thing", &q, CachePolicy::Ttl(Duration::from_secs(60))).await.expect("ok");
        assert_eq!(v.data, 42);
        assert_eq!(hits.load(Ordering::SeqCst), 3);
        let v: Envelope<i32> = c.get("/thing", &q, CachePolicy::Ttl(Duration::from_secs(60))).await.expect("ok");
        assert_eq!(v.data, 42);
        assert_eq!(hits.load(Ordering::SeqCst), 3, "second call served from cache");
    }
}
