//! Bounded, session-only profile images. Never use the authenticated client or poster cache.

use std::{io::Cursor, time::Duration};

use crate::api::models::User;
use image::{ImageFormat, ImageReader, RgbaImage, imageops::FilterType};
use url::Url;

const MAX_BYTES: usize = 1024 * 1024;
const MAX_DIMENSION: u32 = 1024;
const AVATAR_SIDE: u32 = 128;

/// Select an approved CDN URL for the **server-verified** account.
/// Empty, unsupported or excessively long URLs produce the same placeholder as a guest.
pub fn profile_url(user: &User) -> Option<Url> {
    let text = user.avatar.as_ref()?.url.trim();
    if user.id <= 0 || text.len() > 2048 {
        return None;
    }
    let url = super::images::validate(text).ok()?;
    (url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.fragment().is_none())
    .then_some(url)
}

/// Fetch an image only for this account. The throwaway client sends no account
/// credential and follows no redirects. Nothing is cached on disk or globally.
/// Missing, rejected or expired images return `None` for the UI placeholder.
pub async fn fetch(user: &User) -> Option<RgbaImage> {
    let url = profile_url(user)?;
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(8))
        .build()
        .ok()?;
    let mut response = client
        .get(url)
        .header(reqwest::header::ACCEPT, "image/webp,image/jpeg,image/png")
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    if !response.status().is_success()
        || response.content_length().is_some_and(|n| n > MAX_BYTES as u64)
    {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if chunk.len() > MAX_BYTES.saturating_sub(bytes.len()) {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    tokio::task::spawn_blocking(move || square(&bytes)).await.ok()?
}

/// Decode bounded raster bytes into a centered square matching object-fit: cover.
/// Raster format and dimensions are checked before allocating decoded pixels.
fn square(bytes: &[u8]) -> Option<RgbaImage> {
    if bytes.is_empty() || bytes.len() > MAX_BYTES {
        return None;
    }
    let format = image::guess_format(bytes).ok()?;
    if !matches!(format, ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP) {
        return None;
    }
    let (width, height) = ImageReader::with_format(Cursor::new(bytes), format)
        .into_dimensions().ok()?;
    if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION {
        return None;
    }
    let source = image::load_from_memory_with_format(bytes, format).ok()?;
    Some(source.resize_to_fill(AVATAR_SIDE, AVATAR_SIDE, FilterType::Triangle).to_rgba8())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::models::Avatar;
    use image::{DynamicImage, Rgba};

    fn user(url: &str) -> User {
        User { id: 7, username: "Fixture".into(), avatar: Some(Avatar { url: url.into() }) }
    }

    #[test]
    fn profile_sources_stay_on_known_https_hosts() {
        assert!(profile_url(&user("https://cover.imglib.info/avatar/fixture.png")).is_some());
        assert!(profile_url(&User::default()).is_none());
        for raw in ["", "http://imglib.info/avatar", "https://imglib.info.example/avatar",
            "https://name:pass@imglib.info/avatar", "https://imglib.info:444/avatar",
            "https://imglib.info/avatar#fragment"] {
            assert!(profile_url(&user(raw)).is_none(), "{raw}");
        }
    }

    fn png(bitmap: RgbaImage) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(bitmap).write_to(&mut out, ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn square_crops_center_with_alpha_and_refuses_non_raster_or_large_images() {
        let stripes = RgbaImage::from_fn(384, 128, |x, _| {
            if (128..256).contains(&x) { Rgba([11, 22, 33, 191]) }
            else { Rgba([120, 20, 30, 255]) }
        });
        let cropped = square(&png(stripes)).unwrap();
        assert_eq!(cropped.dimensions(), (128, 128));
        assert!(cropped.pixels().all(|pixel| *pixel == Rgba([11, 22, 33, 191])));
        assert!(square(b"<svg>").is_none());
        assert!(square(&png(RgbaImage::new(MAX_DIMENSION + 1, 1))).is_none());
        assert!(square(&vec![0; MAX_BYTES + 1]).is_none());
    }
}
