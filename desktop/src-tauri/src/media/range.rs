//! HTTP `Range` header parsing and chunk arithmetic.

/// Inclusive byte range `[start, end]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteRange {
    /// First byte.
    pub start: u64,
    /// Last byte (inclusive).
    pub end: u64,
}

impl ByteRange {
    /// Number of bytes in the range.
    pub fn len(&self) -> u64 {
        self.end - self.start + 1
    }

    /// Always `false`: an inclusive range contains at least one byte.
    pub fn is_empty(&self) -> bool {
        false
    }
}

/// Result of interpreting a `Range` header against a resource of known size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeRequest {
    /// No (or unsupported multi-range) header → serve the whole body with `200`.
    Full,
    /// A satisfiable single range → `206`.
    Partial(ByteRange),
    /// Unsatisfiable → `416`.
    Unsatisfiable,
}

/// Parses a single-range `Range` header (`bytes=a-b`, `bytes=a-`, `bytes=-n`).
///
/// # Arguments
/// * `header` – raw header value (`None` when absent).
/// * `total` – resource size in bytes.
///
/// # Returns
/// How the request should be answered. Multi-range requests degrade to [`RangeRequest::Full`].
pub fn parse_range(header: Option<&str>, total: u64) -> RangeRequest {
    let Some(h) = header else { return RangeRequest::Full };
    let Some(spec) = h.trim().strip_prefix("bytes=") else { return RangeRequest::Full };
    if spec.contains(',') || total == 0 {
        return if total == 0 { RangeRequest::Unsatisfiable } else { RangeRequest::Full };
    }
    let Some((a, b)) = spec.split_once('-') else { return RangeRequest::Full };
    let (a, b) = (a.trim(), b.trim());
    let last = total - 1;
    let range = match (a.is_empty(), b.is_empty()) {
        // bytes=-n → last n bytes
        (true, false) => match b.parse::<u64>() {
            Ok(0) | Err(_) => return RangeRequest::Unsatisfiable,
            Ok(n) => ByteRange { start: total.saturating_sub(n), end: last },
        },
        // bytes=a-
        (false, true) => match a.parse::<u64>() {
            Ok(s) if s <= last => ByteRange { start: s, end: last },
            _ => return RangeRequest::Unsatisfiable,
        },
        // bytes=a-b
        (false, false) => match (a.parse::<u64>(), b.parse::<u64>()) {
            (Ok(s), Ok(e)) if s <= e && s <= last => ByteRange { start: s, end: e.min(last) },
            _ => return RangeRequest::Unsatisfiable,
        },
        (true, true) => return RangeRequest::Full,
    };
    RangeRequest::Partial(range)
}

/// Parses the total size from a `Content-Range: bytes 0-0/12345` header.
///
/// # Arguments
/// * `v` – header value.
///
/// # Returns
/// Total size, or `None` when unknown (`*`) or malformed.
pub fn parse_content_range_total(v: &str) -> Option<u64> {
    v.rsplit_once('/')?.1.trim().parse().ok()
}

/// Chunk index containing byte `offset`.
///
/// # Arguments
/// * `offset` – byte offset.
/// * `chunk_size` – chunk size (> 0).
pub fn chunk_of(offset: u64, chunk_size: u64) -> u64 {
    offset / chunk_size
}

/// Inclusive byte range covered by chunk `idx`.
///
/// # Arguments
/// * `idx` – chunk index.
/// * `chunk_size` – chunk size.
/// * `total` – resource size.
pub fn chunk_bounds(idx: u64, chunk_size: u64, total: u64) -> ByteRange {
    let start = idx * chunk_size;
    ByteRange { start, end: ((idx + 1) * chunk_size).min(total).saturating_sub(1) }
}

/// Number of chunks needed for `total` bytes.
pub fn chunk_count(total: u64, chunk_size: u64) -> u64 {
    total.div_ceil(chunk_size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_ranges() {
        assert_eq!(parse_range(None, 100), RangeRequest::Full);
        assert_eq!(parse_range(Some("bytes=0-"), 100), RangeRequest::Partial(ByteRange { start: 0, end: 99 }));
        assert_eq!(parse_range(Some("bytes=10-19"), 100), RangeRequest::Partial(ByteRange { start: 10, end: 19 }));
        assert_eq!(parse_range(Some("bytes=90-500"), 100), RangeRequest::Partial(ByteRange { start: 90, end: 99 }));
        assert_eq!(parse_range(Some("bytes=-10"), 100), RangeRequest::Partial(ByteRange { start: 90, end: 99 }));
        assert_eq!(parse_range(Some("bytes=-1000"), 100), RangeRequest::Partial(ByteRange { start: 0, end: 99 }));
    }

    #[test]
    fn rejects_bad_ranges() {
        assert_eq!(parse_range(Some("bytes=100-"), 100), RangeRequest::Unsatisfiable);
        assert_eq!(parse_range(Some("bytes=20-10"), 100), RangeRequest::Unsatisfiable);
        assert_eq!(parse_range(Some("bytes=-0"), 100), RangeRequest::Unsatisfiable);
        assert_eq!(parse_range(Some("bytes=0-1,5-6"), 100), RangeRequest::Full);
        assert_eq!(parse_range(Some("items=0-1"), 100), RangeRequest::Full);
    }

    #[test]
    fn content_range_and_chunks() {
        assert_eq!(parse_content_range_total("bytes 0-0/12345"), Some(12345));
        assert_eq!(parse_content_range_total("bytes 0-0/*"), None);
        assert_eq!(chunk_count(10, 4), 3);
        assert_eq!(chunk_bounds(2, 4, 10), ByteRange { start: 8, end: 9 });
        assert_eq!(chunk_of(7, 4), 1);
        assert_eq!(ByteRange { start: 8, end: 9 }.len(), 2);
    }
}
