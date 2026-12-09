//! Image proxy with a disk cache for covers, backgrounds and avatars.
//!
//! The UI loads every remote picture through `http://127.0.0.1:<port>/<token>/img?u=<url>`:
//! * images are fetched by Rust with the headers the CDN expects (no UI-client referrer/tracking
//!   rules can block them);
//! * each image is downloaded once and kept on disk, so lists render instantly on the next visit
//!   and work offline;
//! * only known AniLib CDN hosts are allowed (the proxy cannot be abused as an open relay).

use std::path::{Path, PathBuf};
use std::time::Duration;

use bytes::Bytes;

use crate::error::{AppError, AppResult};
use crate::net::client::{SITE_URL, USER_AGENT};

/// Host suffixes the proxy is allowed to fetch from.
/// The network moves covers between CDNs from time to time (e.g. `cover.imglib.info` →
/// `cover.mixlib.me`), so every known AniLib/lib.social domain family is listed here.
const ALLOWED_SUFFIXES: [&str; 6] = ["imglib.info", "mixlib.me", "cdnlibs.org", "lib.social", "animelib.org", "animelib.me"];

/// Maximum image size accepted from the CDN (15 MiB).
const MAX_BYTES: usize = 15 * 1024 * 1024;

/// Checks that `raw` is an https URL on an allowed CDN host.
///
/// # Arguments
/// * `raw` – URL from the query string.
///
/// # Returns
/// The parsed URL.
///
/// # Errors
/// [`AppError::Other`] for invalid URLs, non-https schemes or foreign hosts.
pub fn validate(raw: &str) -> AppResult<url::Url> {
    let u = url::Url::parse(raw).map_err(|e| AppError::Other(format!("плохой URL картинки: {e}")))?;
    let host = u.host_str().unwrap_or_default().to_ascii_lowercase();
    let ok_host = ALLOWED_SUFFIXES.iter().any(|s| host == *s || host.ends_with(&format!(".{s}")));
    if u.scheme() != "https" || !ok_host {
        return Err(AppError::Other(format!("хост картинки не разрешён: {host}")));
    }
    Ok(u)
}

/// Cache file name for a URL (`sha256` prefix).
///
/// # Arguments
/// * `url` – normalised URL.
pub fn cache_key(url: &str) -> String {
    crate::media::asset::asset_id(url)
}

/// Guesses a MIME type from magic bytes (fallback `image/jpeg`).
///
/// # Arguments
/// * `b` – file head.
pub fn sniff_mime(b: &[u8]) -> &'static str {
    match b {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [b'G', b'I', b'F', ..] => "image/gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        [_, _, _, _, b'f', b't', b'y', b'p', b'a', b'v', b'i', b'f', ..] => "image/avif",
        [b'<', ..] => "image/svg+xml",
        _ => "image/jpeg",
    }
}

/// Returns the image bytes from the disk cache or downloads and stores them.
///
/// # Arguments
/// * `dir` – cache directory.
/// * `http` – shared client.
/// * `raw` – image URL.
///
/// # Returns
/// `(bytes, mime type)`.
///
/// # Errors
/// Validation, network or HTTP errors.
pub async fn fetch_cached(dir: &Path, http: &reqwest::Client, raw: &str) -> AppResult<(Bytes, &'static str)> {
    let url = validate(raw)?;
    let path: PathBuf = dir.join(cache_key(url.as_str()));
    if let Ok(b) = tokio::fs::read(&path).await {
        if !b.is_empty() {
            let mime = sniff_mime(&b);
            return Ok((Bytes::from(b), mime));
        }
    }
    let res = http
        .get(url.as_str())
        .header("User-Agent", USER_AGENT)
        .header("Referer", format!("{SITE_URL}/"))
        .header("Accept", "image/avif,image/webp,image/*,*/*;q=0.8")
        .timeout(Duration::from_secs(20))
        .send()
        .await?;
    let status = res.status();
    if !status.is_success() {
        return Err(AppError::Http { status: status.as_u16(), message: "картинка недоступна".into() });
    }
    let bytes = res.bytes().await?;
    if bytes.len() > MAX_BYTES || bytes.is_empty() {
        return Err(AppError::Other("картинка пустая или слишком большая".into()));
    }
    tokio::fs::create_dir_all(dir).await?;
    // Write via temp file + rename so a crash never leaves a truncated cache entry.
    let tmp = path.with_extension("tmp");
    tokio::fs::write(&tmp, &bytes).await?;
    let _ = tokio::fs::rename(&tmp, &path).await;
    Ok((bytes.clone(), sniff_mime(&bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_hosts_and_schemes() {
        assert!(validate("https://cover.imglib.info/uploads/a.jpg").is_ok());
        assert!(validate("https://api.cdnlibs.org/x.png").is_ok());
        assert!(validate("https://cover.mixlib.me/uploads/anime/1/cover/a.jpg").is_ok());
        assert!(validate("http://cover.imglib.info/a.jpg").is_err(), "http is rejected");
        assert!(validate("https://evil.com/a.jpg").is_err());
        assert!(validate("https://imglib.info.evil.com/a.jpg").is_err());
        assert!(validate("not a url").is_err());
    }

    #[test]
    fn sniffs_common_formats() {
        assert_eq!(sniff_mime(&[0x89, b'P', b'N', b'G', 0]), "image/png");
        assert_eq!(sniff_mime(b"RIFF\0\0\0\0WEBPVP8"), "image/webp");
        assert_eq!(sniff_mime(&[0xff, 0xd8, 0xff]), "image/jpeg");
        assert_eq!(sniff_mime(b"GIF89a"), "image/gif");
    }

    #[tokio::test]
    async fn rejects_foreign_hosts_before_any_network() {
        let dir = tempfile::tempdir().expect("tmp");
        let r = fetch_cached(dir.path(), &reqwest::Client::new(), "https://example.com/a.jpg").await;
        assert!(r.is_err());
    }
}
