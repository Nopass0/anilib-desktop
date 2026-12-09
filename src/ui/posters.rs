//! Bounded native poster fetch and rendering for catalog and feed cards.

use std::{collections::{HashMap, HashSet}, io::Cursor, path::PathBuf, sync::Arc, time::Duration};

use anilib_native::{api::models::AnimeSummary, media::images};
use futures_util::{StreamExt, stream};
use gpui::{Context, Image, ImageFormat};

use super::WindowState;

/// Keep only the current page's thumbnails in the view. HTTP and disk work stay off the UI thread.
pub(super) struct Posters {
    pub(super) images: HashMap<String, Arc<Image>>,
    client: Option<reqwest::Client>,
    cache: Option<PathBuf>,
}

impl Posters {
    /// Create an isolated no-redirect client and an application-owned public poster cache.
    pub(super) fn new() -> Self {
        let client = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(10)).build().ok();
        Self { images: HashMap::new(), client, cache: crate::public_cache_dir().map(|root| root.with_file_name("posters-v1")) }
    }
}

/// Pick a public CDN thumbnail for this title, preferring the smallest supplied rendition.
pub(super) fn url(title: &AnimeSummary) -> Option<&str> {
    let cover = title.cover.as_ref()?;
    [&cover.thumbnail, &cover.md, &cover.default_url].into_iter().map(|text| text.trim())
        .find(|item| {
            if item.len() > 2048 { return false; }
            images::validate(item).is_ok_and(|url|
                url.username().is_empty() && url.password().is_none() && url.port().is_none())
        })
}

/// Accept bounded raster thumbnails, not markup, animation, or arbitrary oversized images.
fn raster(bytes: &[u8]) -> Option<Image> {
    if bytes.is_empty() || bytes.len() > 2 * 1024 * 1024 { return None; }
    let (format, decoder) = match image::guess_format(bytes).ok()? {
        image::ImageFormat::Jpeg => (ImageFormat::Jpeg, image::ImageFormat::Jpeg),
        image::ImageFormat::Png => (ImageFormat::Png, image::ImageFormat::Png),
        image::ImageFormat::WebP => (ImageFormat::Webp, image::ImageFormat::WebP),
        _ => return None,
    };
    let (w, h) = image::ImageReader::with_format(Cursor::new(bytes), decoder).into_dimensions().ok()?;
    (w > 0 && h > 0 && w <= 1280 && h <= 1920).then(|| Image::from_bytes(format, bytes.to_vec()))
}

impl WindowState {
    /// Load across up to six connections and discard results from previous searches or pages.
    pub(super) fn schedule_posters(&mut self, titles: &[AnimeSummary], generation: u64, cx: &mut Context<Self>) {
        self.posters.images.clear();
        let (Some(client), Some(cache)) = (self.posters.client.clone(), self.posters.cache.clone()) else { return; };
        let mut seen = HashSet::new();
        let urls = titles.iter().take(60).filter_map(url).filter(|url| seen.insert(*url))
            .map(str::to_owned).collect::<Vec<_>>();
        if urls.is_empty() { return; }
        let (tx, mut rx) = tokio::sync::mpsc::channel(12);
        self.runtime.spawn(async move {
            let mut work = stream::iter(urls).map(|url| {
                let client = client.clone();
                let cache = cache.clone();
                async move {
                    let (bytes, _) = tokio::time::timeout(Duration::from_secs(12),
                        images::fetch_cached(&cache, &client, &url)).await.ok()?.ok()?;
                    let img = raster(&bytes)?;
                    Some((url, Arc::new(img)))
                }
            }).buffer_unordered(6);
            loop {
                tokio::select! {
                    _ = tx.closed() => break,
                    next = work.next() => match next {
                        Some(Some(item)) => if tx.send(item).await.is_err() { break; },
                        Some(None) => {},
                        None => break,
                    },
                };
            }
        });
        cx.spawn(async move |this, cx| {
            let mut batch = Vec::with_capacity(6);
            while rx.recv_many(&mut batch, 6).await != 0 {
                if !this.update(cx, |state, cx| {
                    if state.generation != generation { return false; }
                    state.posters.images.extend(batch.drain(..));
                    cx.notify();
                    true
                }).unwrap_or(false) { break; }
            }
        }).detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anilib_native::api::models::Cover;

    #[test]
    fn chooses_a_valid_thumbnail_then_a_fallback() {
        let mut result = AnimeSummary { cover: Some(Cover {
            thumbnail: "https://cover.cdnlibs.org/thumbnail.jpg".into(),
            md: "https://cover.imglib.info/full.jpg".into(),
            ..Cover::default()
        }), ..AnimeSummary::default() };
        assert!(url(&result).is_some_and(|s| s.ends_with("thumbnail.jpg")));
        result.cover.as_mut().unwrap().thumbnail = "https://x:secret@cover.cdnlibs.org/a.jpg".into();
        assert!(url(&result).is_some_and(|s| s.ends_with("full.jpg")));
        result.cover.as_mut().unwrap().md = "https://cover.cdnlibs.org.evil.test/full.jpg".into();
        assert!(url(&result).is_none());
    }

    #[test]
    fn ignores_html_and_oversized_payloads() {
        assert!(raster(b"<html>Forbidden</html>").is_none());
        assert!(raster(&vec![0; 2 * 1024 * 1024 + 1]).is_none());
        let mut png = Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(8, 12).write_to(&mut png, image::ImageFormat::Png).unwrap();
        assert!(raster(png.get_ref()).is_some());
    }
}
