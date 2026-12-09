//! In-memory TTL cache for API responses with request coalescing.
//!
//! Two goals: fewer requests to the server (so we stay well below its rate limit) and instant UI
//! when navigating back and forth. If several components ask for the same URL at the same time,
//! only one network request is made and all callers receive its result.

use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use tokio::sync::OnceCell;
use tokio::time::Instant;

use crate::error::AppResult;

/// A cached response body together with its expiry time.
#[derive(Debug, Clone)]
struct Entry {
    body: Arc<str>,
    expires: Instant,
    inserted: Instant,
}

/// Shared slot that every concurrent caller of the same key awaits.
type Inflight = Arc<OnceCell<AppResult<Arc<str>>>>;

/// TTL cache keyed by request URL.
#[derive(Debug)]
pub struct ResponseCache {
    capacity: usize,
    entries: Mutex<HashMap<String, Entry>>,
    inflight: Mutex<HashMap<String, Inflight>>,
}

impl ResponseCache {
    /// Creates a cache.
    ///
    /// # Arguments
    /// * `capacity` – maximum number of stored bodies; the oldest are evicted first.
    pub fn new(capacity: usize) -> Self {
        Self { capacity: capacity.max(1), entries: Mutex::new(HashMap::new()), inflight: Mutex::new(HashMap::new()) }
    }

    /// Returns a fresh cached body for `key`, if any.
    ///
    /// # Arguments
    /// * `key` – cache key (full URL).
    pub fn get(&self, key: &str) -> Option<Arc<str>> {
        let entries = self.entries.lock();
        entries.get(key).filter(|e| e.expires > Instant::now()).map(|e| e.body.clone())
    }

    /// Stores a body.
    ///
    /// # Arguments
    /// * `key` – cache key.
    /// * `body` – response text.
    /// * `ttl` – lifetime of the entry.
    pub fn put(&self, key: &str, body: Arc<str>, ttl: Duration) {
        let now = Instant::now();
        let mut entries = self.entries.lock();
        entries.retain(|_, e| e.expires > now);
        while entries.len() >= self.capacity {
            // Evict the oldest entry (O(n) is fine for a few hundred entries).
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
    ///
    /// # Arguments
    /// * `needle` – substring to match against keys.
    pub fn invalidate_matching(&self, needle: &str) {
        self.entries.lock().retain(|k, _| !k.contains(needle));
    }

    /// Drops all entries.
    pub fn clear(&self) {
        self.entries.lock().clear();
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
}
