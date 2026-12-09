//! Adaptive, polite request limiter.
//!
//! The API answers `429 Too Many Requests` when a client is too fast. Instead of trying to look
//! like many different clients, this limiter *slows down* when the server asks it to and speeds up
//! again gradually:
//!
//! * at most `max_concurrency` requests are in flight;
//! * request start times are spaced by the current `interval`;
//! * on `429` the interval is doubled (up to `max_interval`) and all requests pause until the
//!   server's `Retry-After` moment;
//! * every success shrinks the interval by 10 % back towards `min_interval`.

use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::Instant;

/// Static limiter configuration.
#[derive(Debug, Clone, Copy)]
pub struct LimiterConfig {
    /// Fastest allowed spacing between request starts.
    pub min_interval: Duration,
    /// Slowest spacing reached after repeated throttling.
    pub max_interval: Duration,
    /// Maximum simultaneous requests.
    pub max_concurrency: usize,
}

impl Default for LimiterConfig {
    /// 8 parallel requests, 40 ms – 4 s spacing (backs off automatically on 429).
    fn default() -> Self {
        Self {
            min_interval: Duration::from_millis(40),
            max_interval: Duration::from_secs(4),
            max_concurrency: 8,
        }
    }
}

/// Mutable scheduling state (guarded by a mutex).
#[derive(Debug)]
struct State {
    /// Current spacing between request starts.
    interval: Duration,
    /// Earliest moment the next request may start.
    next_slot: Instant,
}

/// Token that keeps a concurrency slot occupied until dropped.
pub struct LimiterPermit {
    _permit: OwnedSemaphorePermit,
}

/// Adaptive limiter shared by all API calls (cheap to clone via `Arc`).
#[derive(Debug)]
pub struct AdaptiveLimiter {
    cfg: LimiterConfig,
    state: Mutex<State>,
    sem: Arc<Semaphore>,
}

impl AdaptiveLimiter {
    /// Creates a limiter.
    ///
    /// # Arguments
    /// * `cfg` – limits; `max_concurrency` is clamped to at least 1.
    pub fn new(cfg: LimiterConfig) -> Self {
        Self {
            sem: Arc::new(Semaphore::new(cfg.max_concurrency.max(1))),
            state: Mutex::new(State { interval: cfg.min_interval, next_slot: Instant::now() }),
            cfg,
        }
    }

    /// Waits for a concurrency slot and for the next free time slot.
    ///
    /// How it works: the slot is *reserved* under the lock (so concurrent callers get
    /// consecutive, non-overlapping start times) and then awaited without holding the lock.
    ///
    /// # Returns
    /// A permit that must be held for the duration of the request.
    pub async fn acquire(&self) -> LimiterPermit {
        // The semaphore is never closed, so acquire cannot fail; fall back to a fresh one defensively.
        let permit = match self.sem.clone().acquire_owned().await {
            Ok(p) => p,
            Err(_) => Arc::new(Semaphore::new(1)).acquire_owned().await.expect("fresh semaphore"),
        };
        let start_at = {
            let mut st = self.state.lock();
            let interval = st.interval;
            reserve_slot(&mut st.next_slot, interval, Instant::now())
        };
        tokio::time::sleep_until(start_at).await;
        LimiterPermit { _permit: permit }
    }

    /// Reports a successful response: shrink the interval by 10 % (not below the minimum).
    pub fn on_success(&self) {
        let mut st = self.state.lock();
        st.interval = st.interval.mul_f64(0.9).max(self.cfg.min_interval);
    }

    /// Reports throttling (`429`): double the interval and pause everybody.
    ///
    /// # Arguments
    /// * `retry_after` – server-provided delay; when `None`, pauses for 4× the new interval.
    ///
    /// # Returns
    /// The delay the caller should wait before retrying.
    pub fn on_throttled(&self, retry_after: Option<Duration>) -> Duration {
        let mut st = self.state.lock();
        st.interval = (st.interval * 2).min(self.cfg.max_interval);
        let pause = retry_after.unwrap_or(st.interval * 4).min(Duration::from_secs(60));
        let resume = Instant::now() + pause;
        if resume > st.next_slot {
            st.next_slot = resume;
        }
        pause
    }

    /// Current spacing between request starts (for diagnostics/tests).
    pub fn interval(&self) -> Duration {
        self.state.lock().interval
    }
}

/// Reserves the next start slot.
///
/// # Arguments
/// * `next_slot` – shared "earliest next start" cursor, advanced by `interval`.
/// * `interval` – spacing to apply after the reserved slot.
/// * `now` – current time.
///
/// # Returns
/// The instant at which the caller may start (never earlier than `now`).
pub(crate) fn reserve_slot(next_slot: &mut Instant, interval: Duration, now: Instant) -> Instant {
    let start = if *next_slot > now { *next_slot } else { now };
    *next_slot = start + interval;
    start
}

/// Computes a "full jitter" exponential backoff delay.
///
/// # Arguments
/// * `attempt` – zero-based retry number.
/// * `base` – delay of the first retry.
/// * `cap` – upper bound.
/// * `unit_random` – random number in `[0, 1)`; injected for deterministic tests.
///
/// # Returns
/// A delay in `[base/2 * 2^attempt, base * 2^attempt]`, capped at `cap`.
pub fn backoff_delay(attempt: u32, base: Duration, cap: Duration, unit_random: f64) -> Duration {
    let exp = base.saturating_mul(1u32 << attempt.min(16)).min(cap);
    exp.mul_f64(0.5 + 0.5 * unit_random.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserve_slot_spaces_consecutive_requests() {
        let now = Instant::now();
        let mut cursor = now;
        let i = Duration::from_millis(100);
        assert_eq!(reserve_slot(&mut cursor, i, now), now);
        assert_eq!(reserve_slot(&mut cursor, i, now), now + i);
        assert_eq!(reserve_slot(&mut cursor, i, now), now + i * 2);
    }

    #[test]
    fn reserve_slot_never_returns_past_instant() {
        let now = Instant::now();
        let mut cursor = now;
        let later = now + Duration::from_secs(5);
        assert_eq!(reserve_slot(&mut cursor, Duration::from_millis(10), later), later);
    }

    #[tokio::test(start_paused = true)]
    async fn throttling_doubles_interval_and_success_recovers() {
        let lim = AdaptiveLimiter::new(LimiterConfig {
            min_interval: Duration::from_millis(100),
            max_interval: Duration::from_millis(800),
            max_concurrency: 2,
        });
        lim.on_throttled(Some(Duration::from_millis(50)));
        assert_eq!(lim.interval(), Duration::from_millis(200));
        for _ in 0..10 {
            lim.on_throttled(None);
        }
        assert_eq!(lim.interval(), Duration::from_millis(800));
        for _ in 0..100 {
            lim.on_success();
        }
        assert_eq!(lim.interval(), Duration::from_millis(100));
    }

    #[tokio::test(start_paused = true)]
    async fn acquire_waits_for_retry_after() {
        let lim = AdaptiveLimiter::new(LimiterConfig::default());
        let t0 = Instant::now();
        lim.on_throttled(Some(Duration::from_secs(2)));
        let _p = lim.acquire().await;
        assert!(Instant::now() - t0 >= Duration::from_secs(2));
    }

    #[test]
    fn backoff_is_bounded_and_monotonic_in_attempt() {
        let b = Duration::from_millis(500);
        let cap = Duration::from_secs(10);
        assert_eq!(backoff_delay(0, b, cap, 1.0), b);
        assert_eq!(backoff_delay(0, b, cap, 0.0), b / 2);
        assert_eq!(backoff_delay(3, b, cap, 1.0), Duration::from_secs(4));
        assert_eq!(backoff_delay(30, b, cap, 1.0), cap);
    }
}
