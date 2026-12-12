//! One fixed-size response for a supervisor-owned, private trial channel.
//!
//! The caller must launch the designated executable, give only that child
//! the challenge and response endpoint, and monitor its original process
//! handle. This module neither identifies processes nor promotes any slot.

use ring::rand::{SecureRandom, SystemRandom};
use std::time::{Duration, Instant};

const MARKER: &[u8; 8] = b"ANILIBR1";
/// Size of the binary one-shot readiness response.
pub const RESPONSE_BYTES: usize = 24;
/// Upper bound for the caller's startup response window.
pub const MAX_WAIT: Duration = Duration::from_secs(30);

/// Why a readiness exchange was rejected.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    /// Wait must be positive, bounded and representable by the local clock.
    InvalidWindow,
    /// The OS could not supply fresh random challenge bytes.
    Entropy,
    /// An event arrived outside the allowed monotonic window or moved backwards.
    Clock,
    /// The response exceeded its fixed length or did not match this attempt.
    Response,
    /// The original endpoint reached EOF without a full valid response.
    Eof,
    /// This exchange has already accepted or rejected a response.
    Finished,
}

/// In-memory state for a single trial. Intentionally has no clone or debug output.
pub struct Readiness {
    challenge: [u8; 16],
    until: Instant,
    last: Instant,
    response: [u8; RESPONSE_BYTES],
    received: usize,
    finished: bool,
}

impl Readiness {
    /// Create a fresh child challenge, valid before `start + wait`.
    ///
    /// Supply the current monotonic `start` and a positive `wait` of at
    /// most [MAX_WAIT]. No process is spawned here. An unavailable OS RNG
    /// or an invalid wait returns an error, not a deterministic challenge.
    pub fn new(start: Instant, wait: Duration) -> Result<Self, Error> {
        let mut challenge = [0u8; 16];
        SystemRandom::new().fill(&mut challenge).map_err(|_| Error::Entropy)?;
        Self::from_challenge(start, wait, challenge)
    }

    fn from_challenge(start: Instant, wait: Duration, challenge: [u8; 16]) -> Result<Self, Error> {
        if wait.is_zero() || wait > MAX_WAIT { return Err(Error::InvalidWindow); }
        let until = start.checked_add(wait).ok_or(Error::InvalidWindow)?;
        Ok(Self {
            challenge, until, last: start, response: [0; RESPONSE_BYTES], received: 0, finished: false,
        })
    }

    /// Borrow the secret challenge to pass over an inherited private channel.
    ///
    /// Do not place it in command arguments, environment, logs or shared files.
    #[must_use]
    pub fn challenge(&self) -> &[u8; 16] { &self.challenge }

    /// Feed a chunk from the designated child's private response channel.
    ///
    /// `now` is a fresh sample from the same monotonic clock, taken when
    /// the chunk is received. Returns true once for a complete matching
    /// record, false for a prefix, or an error. The caller must also check
    /// the child remains healthy before attempting to commit its slot.
    pub fn receive(&mut self, now: Instant, bytes: &[u8]) -> Result<bool, Error> {
        self.check_clock(now)?;
        let Some(end) = self.received.checked_add(bytes.len()).filter(|end| *end <= RESPONSE_BYTES) else {
            self.finished = true;
            return Err(Error::Response);
        };
        self.response[self.received..end].copy_from_slice(bytes);
        self.received = end;
        if end != RESPONSE_BYTES { return Ok(false); }
        self.finished = true;
        if self.response == encode_response(&self.challenge) { Ok(true) } else { Err(Error::Response) }
    }

    /// Reject EOF before a valid record, or a clock outside the allowed window.
    pub fn eof(&mut self, now: Instant) -> Error {
        match self.check_clock(now) {
            Ok(()) => { self.finished = true; Error::Eof }
            Err(error) => error,
        }
    }

    fn check_clock(&mut self, now: Instant) -> Result<(), Error> {
        if self.finished { return Err(Error::Finished); }
        if now < self.last || now >= self.until {
            self.finished = true;
            return Err(Error::Clock);
        }
        self.last = now;
        Ok(())
    }
}

/// Encode the response a designated trial child returns once it is healthy.
///
/// ```
/// use anilib_updater_core::readiness::{encode_response, RESPONSE_BYTES};
/// assert_eq!(encode_response(&[9; 16]).len(), RESPONSE_BYTES);
/// ```
pub fn encode_response(challenge: &[u8; 16]) -> [u8; RESPONSE_BYTES] {
    let mut frame = [0; RESPONSE_BYTES];
    frame[..MARKER.len()].copy_from_slice(MARKER);
    frame[MARKER.len()..].copy_from_slice(challenge);
    frame
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attempt(t: Instant, nonce: u8) -> Readiness {
        Readiness::from_challenge(t, Duration::from_secs(1), [nonce; 16]).unwrap()
    }

    #[test]
    fn accepts_all_transport_split_points_exactly_once() {
        let t = Instant::now();
        let frame = encode_response(&[9; 16]);
        for split in 0..RESPONSE_BYTES {
            let mut a = attempt(t, 9);
            assert_eq!(a.receive(t, &frame[..split]), Ok(false));
            assert_eq!(a.receive(t, &frame[split..]), Ok(true));
            assert_eq!(a.receive(t, &frame), Err(Error::Finished));
        }
    }

    #[test]
    fn rejects_wrong_attempt_invalid_marker_and_oversized_record() {
        let t = Instant::now();
        let mut old = attempt(t, 3);
        assert_eq!(old.receive(t, &encode_response(&[9; 16])), Err(Error::Response));
        let mut frame = encode_response(&[3; 16]);
        frame[0] = b'X';
        assert_eq!(attempt(t, 3).receive(t, &frame), Err(Error::Response));
        let mut long = [0; RESPONSE_BYTES + 1];
        long[..RESPONSE_BYTES].copy_from_slice(&encode_response(&[3; 16]));
        assert_eq!(attempt(t, 3).receive(t, &long), Err(Error::Response));
    }

    #[test]
    fn rejects_eof_timeout_and_backwards_clock() {
        let t = Instant::now();
        let frame = encode_response(&[3; 16]);
        let half = t + Duration::from_millis(500);
        let until = t + Duration::from_secs(1);
        let mut a = attempt(t, 3);
        assert_eq!(a.receive(t, &frame[..5]), Ok(false));
        assert_eq!(a.eof(half), Error::Eof);
        assert_eq!(a.receive(half, &frame[5..]), Err(Error::Finished));
        assert_eq!(attempt(t, 3).receive(until, &frame), Err(Error::Clock));
        let mut a = attempt(t, 3);
        assert_eq!(a.receive(half, &frame[..5]), Ok(false));
        assert_eq!(a.receive(t, &frame[5..]), Err(Error::Clock));
        assert!(matches!(Readiness::new(t, Duration::ZERO), Err(Error::InvalidWindow)));
        assert!(matches!(Readiness::new(t, Duration::from_secs(31)), Err(Error::InvalidWindow)));
    }
}
