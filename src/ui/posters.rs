//! Bounded native poster fetch and rendering for catalog and feed cards.

use std::{collections::{HashMap, HashSet}, io::Cursor, path::PathBuf, sync::Arc, time::Duration};

use anilib_native::{api::models::{AnimeSummary, Cover}, media::images};
use futures_util::{StreamExt, stream};
use gpui::{Context, RenderImage};

use super::WindowState;

/// Keep only the current page's thumbnails in the view. HTTP and disk work stay off the UI thread.
pub(super) struct Posters {
    pub(super) images: HashMap<String, Arc<RenderImage>>,
    pub(super) soft_heroes: HashMap<String, Arc<RenderImage>>,
    client: Option<reqwest::Client>,
    cache: Option<PathBuf>,
}

impl Posters {
    /// Create an isolated no-redirect client and an application-owned public poster cache.
    pub(super) fn new() -> Self {
        let client = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(10)).build().ok();
        Self { images: HashMap::new(), soft_heroes: HashMap::new(), client, cache: crate::public_cache_dir().map(|root| root.with_file_name("posters-v1")) }
    }

    pub(super) fn fetcher(&self) -> Option<(reqwest::Client, PathBuf)> {
        Some((self.client.clone()?, self.cache.clone()?))
    }
}

/// Prefer a medium rendition to avoid stretching the low-resolution feed thumbnails.
pub(super) fn catalog_url(title: &AnimeSummary) -> Option<&str> {
    let cover = title.cover.as_ref()?;
    safe_variant([&cover.md, &cover.thumbnail, &cover.default_url])
}

pub(super) fn title_url(title: &AnimeSummary) -> Option<&str> {
    let cover = title.cover.as_ref()?;
    safe_variant([&cover.default_url, &cover.md, &cover.thumbnail])
}

fn safe_variant(values: [&String; 3]) -> Option<&str> {
    values.into_iter().map(|text| text.trim()).find(|item| safe_url(item))
}

fn safe_url(item: &str) -> bool {
    item.len() <= 2048 && images::validate(item).is_ok_and(|url|
        url.username().is_empty() && url.password().is_none() && url.port().is_none())
}

pub(super) async fn fetch_raster(
    client: &reqwest::Client, cache: &std::path::Path, url: &str,
) -> Option<image::DynamicImage> {
    if !safe_url(url) { return None; }
    let (bytes, _) = tokio::time::timeout(Duration::from_secs(12),
        images::fetch_cached(cache, client, url)).await.ok()?.ok()?;
    tokio::task::spawn_blocking(move || raster(&bytes)).await.ok()?
}

/// Accept bounded raster thumbnails, not markup, animation, or arbitrary oversized images.
pub(super) fn raster(bytes: &[u8]) -> Option<image::DynamicImage> {
    if bytes.is_empty() || bytes.len() > 8 * 1024 * 1024 { return None; }
    let format = match image::guess_format(bytes).ok()? {
        format @ (image::ImageFormat::Jpeg | image::ImageFormat::Png | image::ImageFormat::WebP) => format,
        _ => return None,
    };
    let read = || image::ImageReader::with_format(Cursor::new(bytes), format);
    let (w, h) = read().into_dimensions().ok()?;
    if w == 0 || h == 0 || w > 4096 || h > 4096 || u64::from(w) * u64::from(h) > 8_000_000 {
        return None;
    }
    read().decode().ok()
}

pub(super) fn render_image(source: image::DynamicImage) -> Arc<RenderImage> {
    let mut data = source.into_rgba8();
    for pixel in data.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Arc::new(RenderImage::new([image::Frame::new(data)]))
}

/// Create the 2:3 centered crop used by CSS object-fit:cover before applying
/// GPUI's corner mask. ObjectFit::Cover can put GPUI's mask outside the card.
fn card_image(source: &image::DynamicImage, title: bool) -> Option<Arc<RenderImage>> {
    let units = (source.width() / 2).min(source.height() / 3);
    if units == 0 { return None; }
    let capped = units.min(if title { 240 } else { 180 });
    Some(render_image(source.resize_to_fill(capped * 2, capped * 3, image::imageops::FilterType::Lanczos3)))
}

/// Blur a small copy off the UI thread (18 CSS px at a nominal 1360px viewport).
/// This is actual art blur; it does not pretend to blur UI behind other surfaces.
fn hero_image(source: &image::DynamicImage) -> Arc<RenderImage> {
    let resized = source.resize_to_fill(480, 180, image::imageops::FilterType::Triangle).to_rgb8();
    let mut blurred = image::imageops::blur(&resized, 6.4);
    for pixel in blurred.pixels_mut() {
        let luminance = 0.213 * f32::from(pixel[0]) + 0.715 * f32::from(pixel[1])
            + 0.072 * f32::from(pixel[2]);
        for channel in &mut pixel.0 {
            *channel = ((luminance + 1.3 * (f32::from(*channel) - luminance)) * 0.55)
                .round().clamp(0.0, 255.0) as u8;
        }
    }
    render_image(blurred.into())
}

impl WindowState {
    /// Load across up to six connections and discard results from previous searches or pages.
    pub(super) fn schedule_posters(
        &mut self, titles: &[AnimeSummary], backdrop: Option<&str>, generation: u64, cx: &mut Context<Self>,
    ) {
        let home = self.history.current().active() == Some(super::Section::Latest);
        let title = matches!(self.history.current(), super::Route::Details(_));
        let cover_preview = title.then(|| titles.first()).flatten().and_then(catalog_url)
            .and_then(|url| self.posters.images.remove_entry(url));
        self.posters.images.clear();
        self.posters.images.extend(cover_preview);
        self.posters.soft_heroes.clear();
        let (Some(client), Some(cache)) = (self.posters.client.clone(), self.posters.cache.clone()) else { return; };
        let mut seen = HashSet::new();
        let alternatives = |cover: &Cover, primary: &str| {
            [&cover.md, &cover.thumbnail, &cover.default_url].into_iter().map(|value| value.trim())
                .filter(|value| *value != primary && safe_url(value))
                .map(str::to_owned).collect::<Vec<_>>()
        };
        let urls = titles.iter().take(60).filter_map(|entry| {
            let cover = entry.cover.as_ref()?;
            let url = if title { title_url(entry) } else { catalog_url(entry) }?;
            seen.insert(url).then(|| (url.to_owned(), alternatives(cover, url)))
        }).collect::<Vec<_>>();
        if urls.is_empty() { return; }
        let backdrop = backdrop.map(str::trim).filter(|url| safe_url(url)).map(str::to_owned);
        let (tx, mut rx) = tokio::sync::mpsc::channel(12);
        self.runtime.spawn(async move {
            let mut work = stream::iter(urls.into_iter().enumerate()).map(|(index, (url, alternatives))| {
                let client = client.clone();
                let cache = cache.clone();
                let backdrop = backdrop.clone();
                async move {
                    let include_hero = title || (home && index < 7);
                    let load_cover = async {
                        for variant in std::iter::once(&url).chain(&alternatives) {
                            if let Some(source) = fetch_raster(&client, &cache, variant).await { return Some(source); }
                        }
                        None
                    };
                    let load_backdrop = async {
                        let image_url = backdrop.as_ref().filter(|value| *value != &url)?;
                        tokio::time::timeout(Duration::from_secs(2), fetch_raster(&client, &cache, image_url))
                            .await.ok().flatten()
                    };
                    let (source, backdrop) = tokio::join!(load_cover, load_backdrop);
                    let (card, hero) = tokio::task::spawn_blocking(move || {
                        let source = source?;
                        let card = card_image(&source, title)?;
                        let hero = include_hero.then(|| hero_image(backdrop.as_ref().unwrap_or(&source)));
                        Some((card, hero))
                    }).await.ok()??;
                    Some((url, card, hero))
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
                    for (url, card, hero) in batch.drain(..) {
                        if let Some(hero) = hero { state.posters.soft_heroes.insert(url.clone(), hero); }
                        state.posters.images.insert(url, card);
                    }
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
        assert!(catalog_url(&result).is_some_and(|s| s.ends_with("full.jpg")));
        result.cover.as_mut().unwrap().md = "https://cover.cdnlibs.org.evil.test/full.jpg".into();
        assert!(catalog_url(&result).is_some_and(|s| s.ends_with("thumbnail.jpg")));
        result.cover.as_mut().unwrap().thumbnail = "https://x:secret@cover.cdnlibs.org/a.jpg".into();
        assert!(catalog_url(&result).is_none());
    }

    #[test]
    fn ignores_html_and_oversized_payloads() {
        assert!(raster(b"<html>Forbidden</html>").is_none());
        assert!(raster(&vec![0; 8 * 1024 * 1024 + 1]).is_none());
        let mut png = Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(8, 12).write_to(&mut png, image::ImageFormat::Png).unwrap();
        assert!(raster(png.get_ref()).is_some());
    }
}
