//! In-memory TTL cache for API responses with request coalescing.
//!
//! Two goals: fewer requests to the server (so we stay well below its rate limit) and instant UI
//! when navigating back and forth. If several components ask for the same URL at the same time,
//! only one network request is made and all callers receive its result.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use tokio::sync::OnceCell;
use tokio::time::Instant;

use crate::error::AppResult;

static CACHE_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Result of looking up a key under Stale-While-Revalidate policy.
#[derive(Debug, Clone)]
pub enum CacheLookup {
    /// Entry exists and is within its fresh TTL.
    Fresh(Arc<str>),
    /// Entry expired within `max_stale` and can be served immediately while revalidating.
    Stale(Arc<str>),
    /// No usable cached entry on RAM or disk.
    Miss,
}

/// RAII guard that releases the per-key revalidation slot when background refresh ends.
pub struct RevalidateGuard {
    key: String,
    set: Arc<Mutex<HashSet<String>>>,
}

impl Drop for RevalidateGuard {
    fn drop(&mut self) {
        self.set.lock().remove(&self.key);
    }
}

fn now_unix_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

/// A cached response body together with its expiry time.
#[derive(Debug, Clone)]
struct Entry {
    body: Arc<str>,
    expires: Instant,
    inserted: Instant,
}

/// Shared slot that every concurrent caller of the same key awaits.
type Inflight = Arc<OnceCell<AppResult<Arc<str>>>>;

/// Two-tier (RAM + optional persistent disk) TTL cache keyed by request URL.
#[derive(Debug)]
pub struct ResponseCache {
    capacity: usize,
    entries: Mutex<HashMap<String, Entry>>,
    inflight: Mutex<HashMap<String, Inflight>>,
    revalidating: Arc<Mutex<HashSet<String>>>,
    disk_dir: Option<PathBuf>,
    disk_keys: Arc<Mutex<HashMap<String, PathBuf>>>,
}

impl ResponseCache {
    /// Creates an in-memory cache.
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            entries: Mutex::new(HashMap::new()),
            inflight: Mutex::new(HashMap::new()),
            revalidating: Arc::new(Mutex::new(HashSet::new())),
            disk_dir: None,
            disk_keys: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Creates a two-tier cache backed by persistent storage in `dir`.
    pub fn with_disk_cache(capacity: usize, dir: PathBuf) -> Self {
        Self {
            capacity: capacity.max(1),
            entries: Mutex::new(HashMap::new()),
            inflight: Mutex::new(HashMap::new()),
            revalidating: Arc::new(Mutex::new(HashSet::new())),
            disk_dir: Some(dir),
            disk_keys: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn disk_path_for(&self, key: &str) -> Option<PathBuf> {
        self.disk_dir.as_ref().map(|d| d.join(format!("{}.bin", crate::media::asset::asset_id(key))))
    }

    /// Returns a fresh cached body for `key`, if any.
    pub fn get(&self, key: &str) -> Option<Arc<str>> {
        let entries = self.entries.lock();
        entries.get(key).filter(|e| e.expires > Instant::now()).map(|e| e.body.clone())
    }

    /// Two-tier SWR lookup (checks RAM first, then persistent disk cache).
    pub async fn lookup_swr(&self, key: &str, max_stale: Duration) -> CacheLookup {
        let now = Instant::now();
        {
            let entries = self.entries.lock();
            if let Some(e) = entries.get(key) {
                if e.expires > now {
                    return CacheLookup::Fresh(e.body.clone());
                }
                if now.saturating_duration_since(e.expires) <= max_stale {
                    return CacheLookup::Stale(e.body.clone());
                }
            }
        }

        let Some(path) = self.disk_path_for(key) else {
            return CacheLookup::Miss;
        };
        let Ok(raw) = tokio::fs::read(&path).await else {
            return CacheLookup::Miss;
        };
        if raw.len() < 16 {
            return CacheLookup::Miss;
        }
        let saved_ms = u64::from_le_bytes(raw[0..8].try_into().unwrap_or([0; 8]));
        let ttl_ms = u64::from_le_bytes(raw[8..16].try_into().unwrap_or([0; 8]));
        let Ok(json) = std::str::from_utf8(&raw[16..]) else {
            return CacheLookup::Miss;
        };
        let now_ms = now_unix_ms();
        let age_ms = now_ms.saturating_sub(saved_ms);
        let max_stale_ms = max_stale.as_millis() as u64;
        if age_ms > ttl_ms.saturating_add(max_stale_ms) {
            return CacheLookup::Miss;
        }

        let body: Arc<str> = Arc::from(json);
        self.disk_keys.lock().insert(key.to_owned(), path);
        if age_ms < ttl_ms {
            let rem = Duration::from_millis(ttl_ms - age_ms);
            self.put_ram(key, body.clone(), rem);
            CacheLookup::Fresh(body)
        } else {
            self.put_ram_expired(key, body.clone(), Duration::from_millis(age_ms.saturating_sub(ttl_ms)));
            CacheLookup::Stale(body)
        }
    }

    /// Acquires a single-flight guard for background SWR refresh of `key`.
    pub fn try_begin_revalidate(&self, key: &str) -> Option<RevalidateGuard> {
        let mut set = self.revalidating.lock();
        if set.insert(key.to_owned()) {
            Some(RevalidateGuard { key: key.to_owned(), set: Arc::clone(&self.revalidating) })
        } else {
            None
        }
    }

    fn put_ram(&self, key: &str, body: Arc<str>, ttl: Duration) {
        let now = Instant::now();
        let mut entries = self.entries.lock();
        entries.retain(|_, e| e.expires > now);
        while entries.len() >= self.capacity {
            let oldest = entries.iter().min_by_key(|(_, e)| e.inserted).map(|(k, _)| k.clone());
            match oldest {
                Some(k) => {
                    entries.remove(&k);
                }
                None => break,
            }
        }
        entries.insert(key.to_owned(), Entry { body, expires: now + ttl, inserted: now });
    }

    fn put_ram_expired(&self, key: &str, body: Arc<str>, stale_age: Duration) {
        let now = Instant::now();
        let expires = now.checked_sub(stale_age).unwrap_or(now);
        let mut entries = self.entries.lock();
        if entries.len() >= self.capacity {
            if let Some(oldest) = entries.iter().min_by_key(|(_, e)| e.inserted).map(|(k, _)| k.clone()) {
                entries.remove(&oldest);
            }
        }
        entries.insert(key.to_owned(), Entry { body, expires, inserted: now });
    }

    /// Stores a body in RAM and persists asynchronously to disk (when enabled).
    pub fn put(&self, key: &str, body: Arc<str>, ttl: Duration) {
        self.put_ram(key, body.clone(), ttl);
        if let Some(path) = self.disk_path_for(key) {
            self.disk_keys.lock().insert(key.to_owned(), path.clone());
            let dir = self.disk_dir.clone();
            let saved_ms = now_unix_ms();
            let ttl_ms = ttl.as_millis() as u64;
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                handle.spawn(async move {
                    if let Some(d) = dir {
                        let _ = tokio::fs::create_dir_all(&d).await;
                    }
                    let mut buf = Vec::with_capacity(16 + body.len());
                    buf.extend_from_slice(&saved_ms.to_le_bytes());
                    buf.extend_from_slice(&ttl_ms.to_le_bytes());
                    buf.extend_from_slice(body.as_bytes());
                    let seq = CACHE_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
                    let tmp = path.with_extension(format!("tmp.{seq}"));
                    if tokio::fs::write(&tmp, &buf).await.is_ok() {
                        let _ = tokio::fs::rename(&tmp, &path).await;
                    }
                });
            }
        }
    }

    /// Returns the cached body or runs `fetch` exactly once for all concurrent callers.
    ///
    /// How it works:
    /// 1. A fresh entry is returned immediately.
    /// 2. Otherwise the caller joins (or creates) the in-flight cell for this key and awaits it;
    ///    only the creator's `fetch` future actually runs.
    /// 3. Successful results are stored for `ttl`; errors are *not* cached.
    ///
    /// # Arguments
    /// * `key` – cache key.
    /// * `ttl` – lifetime of a successful result; `Duration::ZERO` disables storing (only coalescing).
    /// * `fetch` – produces the body.
    ///
    /// # Returns
    /// The body or the fetch error.
    pub async fn get_or_fetch<F, Fut>(&self, key: &str, ttl: Duration, fetch: F) -> AppResult<Arc<str>>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = AppResult<Arc<str>>>,
    {
        if let Some(hit) = self.get(key) {
            return Ok(hit);
        }
        let cell: Inflight = {
            let mut inflight = self.inflight.lock();
            inflight.entry(key.to_owned()).or_insert_with(|| Arc::new(OnceCell::new())).clone()
        };
        let result = cell.get_or_init(fetch).await.clone();
        {
            let mut inflight = self.inflight.lock();
            if inflight.get(key).is_some_and(|c| Arc::ptr_eq(c, &cell)) {
                inflight.remove(key);
            }
        }
        if let Ok(body) = &result {
            if !ttl.is_zero() {
                self.put(key, body.clone(), ttl);
            }
        }
        result
    }

    /// Removes every entry whose key contains `needle` (e.g. after changing a bookmark).
    pub fn invalidate_matching(&self, needle: &str) {
        self.entries.lock().retain(|k, _| !k.contains(needle));
        let mut removed_paths = Vec::new();
        self.disk_keys.lock().retain(|k, path| {
            if k.contains(needle) {
                removed_paths.push(path.clone());
                false
            } else {
                true
            }
        });
        for p in removed_paths {
            let _ = std::fs::remove_file(p);
        }
    }

    /// Drops all entries from RAM and clears cached `.bin` files on disk.
    pub fn clear(&self) {
        self.entries.lock().clear();
        self.disk_keys.lock().clear();
        if let Some(dir) = &self.disk_dir {
            if let Ok(read) = std::fs::read_dir(dir) {
                for entry in read.flatten() {
                    let p = entry.path();
                    if p.extension().is_some_and(|e| e == "bin") {
                        let _ = std::fs::remove_file(p);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::AppError;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test(start_paused = true)]
    async fn entries_expire_after_ttl() {
        let c = ResponseCache::new(10);
        c.put("a", Arc::from("1"), Duration::from_secs(1));
        assert_eq!(c.get("a").as_deref(), Some("1"));
        tokio::time::advance(Duration::from_secs(2)).await;
        assert!(c.get("a").is_none());
    }

    #[tokio::test]
    async fn concurrent_callers_share_one_fetch() {
        let c = Arc::new(ResponseCache::new(10));
        let calls = Arc::new(AtomicUsize::new(0));
        let mut tasks = Vec::new();
        for _ in 0..8 {
            let c = c.clone();
            let calls = calls.clone();
            tasks.push(tokio::spawn(async move {
                c.get_or_fetch("k", Duration::from_secs(5), || async move {
                    calls.fetch_add(1, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(30)).await;
                    Ok(Arc::from("body"))
                })
                .await
            }));
        }
        for t in tasks {
            assert_eq!(t.await.expect("join").expect("ok").as_ref(), "body");
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn errors_are_not_cached() {
        let c = ResponseCache::new(10);
        let r = c.get_or_fetch("k", Duration::from_secs(5), || async { Err(AppError::Other("x".into())) }).await;
        assert!(r.is_err());
        let r = c.get_or_fetch("k", Duration::from_secs(5), || async { Ok(Arc::from("ok")) }).await;
        assert_eq!(r.expect("ok").as_ref(), "ok");
    }

    #[test]
    fn evicts_oldest_and_invalidates_by_substring() {
        let c = ResponseCache::new(2);
        c.put("/bookmarks?a", Arc::from("1"), Duration::from_secs(60));
        c.put("/anime?b", Arc::from("2"), Duration::from_secs(60));
        c.put("/anime?c", Arc::from("3"), Duration::from_secs(60));
        assert!(c.get("/bookmarks?a").is_none(), "oldest evicted");
        c.invalidate_matching("/anime");
        assert!(c.get("/anime?b").is_none() && c.get("/anime?c").is_none());
    }

    #[tokio::test]
    async fn disk_cache_persists_across_restarts_and_serves_swr() {
        let dir = tempfile::tempdir().expect("tmp");
        let c1 = ResponseCache::with_disk_cache(8, dir.path().to_path_buf());
        c1.put("https://api/k1", Arc::from("{\"data\":1}"), Duration::from_secs(60));
        // Wait briefly for async disk persistence spawn to finish.
        for _ in 0..30 {
            if dir.path().join(format!("{}.bin", crate::media::asset::asset_id("https://api/k1"))).exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let c2 = ResponseCache::with_disk_cache(8, dir.path().to_path_buf());
        match c2.lookup_swr("https://api/k1", Duration::from_secs(3600)).await {
            CacheLookup::Fresh(b) => assert_eq!(b.as_ref(), "{\"data\":1}"),
            other => panic!("expected Fresh hit, got {other:?}"),
        }

        // Seed an expired-but-stale disk file (saved 10s ago with 1s TTL) -> returns Stale.
        let p2 = dir.path().join(format!("{}.bin", crate::media::asset::asset_id("https://api/k2")));
        let mut stale_raw = Vec::new();
        stale_raw.extend_from_slice(&now_unix_ms().saturating_sub(10_000).to_le_bytes());
        stale_raw.extend_from_slice(&1_000u64.to_le_bytes());
        stale_raw.extend_from_slice(b"{\"data\":2}");
        std::fs::write(&p2, &stale_raw).expect("write stale");

        match c2.lookup_swr("https://api/k2", Duration::from_secs(600)).await {
            CacheLookup::Stale(b) => assert_eq!(b.as_ref(), "{\"data\":2}"),
            other => panic!("expected Stale hit, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn invalidate_and_clear_remove_disk_entries() {
        let dir = tempfile::tempdir().expect("tmp");
        let c = ResponseCache::with_disk_cache(8, dir.path().to_path_buf());
        c.put("/bookmarks?a=1", Arc::from("b"), Duration::from_secs(60));
        c.put("/anime/2", Arc::from("a"), Duration::from_secs(60));
        for _ in 0..30 {
            let count = std::fs::read_dir(dir.path()).expect("ls").count();
            if count >= 2 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        c.invalidate_matching("/bookmarks");
        assert!(matches!(c.lookup_swr("/bookmarks?a=1", Duration::from_secs(60)).await, CacheLookup::Miss));
        assert!(matches!(c.lookup_swr("/anime/2", Duration::from_secs(60)).await, CacheLookup::Fresh(_)));
        c.clear();
        assert!(matches!(c.lookup_swr("/anime/2", Duration::from_secs(60)).await, CacheLookup::Miss));
    }
}
