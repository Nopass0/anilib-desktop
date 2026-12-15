//! Backoff for one serialized background metadata checker. Never starts a worker.

use std::time::{Duration, Instant};

use super::{Error, InstallState, Trust, VerifiedRelease, check_for_update};

const MIN_INTERVAL: Duration = Duration::from_secs(15 * 60);
const MAX_BACKOFF_SECS: u64 = 60 * 60;

/// Whether an explicit discovery request ran or was deferred locally.
#[derive(Debug)]
pub enum Poll {
    /// Nothing was contacted. A later explicit request may try after this delay.
    Deferred(Duration),
    /// The bounded anonymous check completed with a verified offer or an error.
    Checked(Result<Option<VerifiedRelease>, Error>),
}

/// Minimum interval between checks for one installed product.
///
/// Reuse one instance per background worker. This object does not enable
/// discovery, install updates, start threads or retry automatically.
#[derive(Default)]
pub struct CheckSchedule {
    last: Option<(Instant, Duration)>,
}

impl CheckSchedule {
    /// Attempt one metadata check for `trust` and the local `installed` state.
    ///
    /// Use only on a background worker. The exclusive borrow serializes
    /// callers of this instance. A deferred check never builds a client.
    /// The interval starts at completion, not at request start.
    pub fn poll(&mut self, trust: Trust, installed: &InstallState) -> Poll {
        self.poll_with(Instant::now, || check_for_update(trust, installed))
    }

    fn poll_with(
        &mut self,
        clock: impl Fn() -> Instant,
        check: impl FnOnce() -> Result<Option<VerifiedRelease>, Error>,
    ) -> Poll {
        if let Some((last, delay)) = self.last {
            let elapsed = clock().checked_duration_since(last).unwrap_or_default();
            if let Some(remaining) = delay.checked_sub(elapsed).filter(|value| !value.is_zero()) {
                return Poll::Deferred(remaining);
            }
        }
        let result = check();
        let delay = match result {
            Err(Error::RateLimited { retry_after_seconds: Some(seconds) }) =>
                MIN_INTERVAL.max(Duration::from_secs(seconds.min(MAX_BACKOFF_SECS))),
            _ => MIN_INTERVAL,
        };
        self.last = Some((clock(), delay));
        Poll::Checked(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn ordinary_checks_wait_from_completion_and_never_run_during_cooldown() {
        let start = Instant::now();
        let now = Cell::new(start);
        let mut schedule = CheckSchedule::default();
        assert!(matches!(schedule.poll_with(|| now.get(), || {
            now.set(start + Duration::from_secs(25));
            Err(Error::Deadline)
        }), Poll::Checked(Err(Error::Deadline))));
        now.set(start + Duration::from_secs(900));
        assert!(matches!(schedule.poll_with(|| now.get(), || panic!("unexpected check")),
            Poll::Deferred(remaining) if remaining == Duration::from_secs(25)));
        now.set(start + Duration::from_secs(925));
        assert!(matches!(schedule.poll_with(|| now.get(), || Ok(None)), Poll::Checked(Ok(None))));
    }

    #[test]
    fn rate_limits_cannot_shorten_or_exceed_bounded_local_backoff() {
        for (hint, wait) in [(None, 900), (Some(0), 900), (Some(1350), 1350), (Some(u64::MAX), 3600)] {
            let start = Instant::now();
            let mut schedule = CheckSchedule::default();
            assert!(matches!(schedule.poll_with(|| start, || Err(Error::RateLimited {
                retry_after_seconds: hint,
            })), Poll::Checked(Err(Error::RateLimited { .. }))));
            assert!(matches!(schedule.poll_with(|| start - Duration::from_secs(1), || panic!("clock moved backwards")),
                Poll::Deferred(remaining) if remaining == Duration::from_secs(wait)));
            let at = start + Duration::from_secs(wait);
            assert!(matches!(schedule.poll_with(|| at, || Ok(None)), Poll::Checked(Ok(None))));
        }
    }
}
