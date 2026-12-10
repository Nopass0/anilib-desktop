//! Load a cached preview or decode one frame from the lowest practical source.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui::{Context, Div, div, img, prelude::*, px, rgb};

use super::{Palette, WindowState, posters};

fn preview_path(root: &Path, id: i64) -> PathBuf {
    root.join(format!("{id}.jpg"))
}

impl WindowState {
    pub(super) fn load_episode_thumbs(
        &mut self,
        ids: impl Iterator<Item = i64>,
        cx: &mut Context<Self>,
    ) {
        let Some(store) = self.media.thumbnail_store().cloned() else {
            return;
        };
        let dir = store.thumb_dir();
        let ids: Vec<_> = ids.filter(|&id| id > 0).take(40).collect();
        if ids.is_empty() {
            return;
        }
        // Preview files contain generated artwork only. Reuse the installed Tauri
        // cache read-only when available, then write new frames to GPUI's cache.
        let stable = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .map(|root| root.join("org.anilib.desktop").join("thumbs"));
        let generation = self.generation;
        let latest = self.latest.clone();
        #[cfg(windows)]
        let (auth, media, gate) = (
            self.playback
                .generate_previews
                .then(|| self.account.read(cx).api().cloned())
                .flatten(),
            self.media.clone(),
            self.thumbnail_gate.clone(),
        );
        let (tx, mut rx) = tokio::sync::mpsc::channel(12);
        self.runtime.spawn(async move {
            let mut missing = Vec::new();
            for id in ids {
                if tx.is_closed() {
                    return;
                }
                let local = preview_path(&dir, id);
                let old = stable.as_ref().map(|root| preview_path(root, id));
                let frame = tokio::task::spawn_blocking(move || {
                    read_preview(&local).or_else(|| old.as_deref().and_then(read_preview))
                })
                .await
                .ok()
                .flatten();
                if let Some(frame) = frame {
                    if tx.send((id, frame)).await.is_err() {
                        return;
                    }
                } else {
                    missing.push(id);
                }
            }
            #[cfg(windows)]
            if let Some(auth) = auth {
                for id in missing.into_iter().take(30) {
                    let Ok(_permit) = gate.acquire().await else {
                        break;
                    };
                    if tx.is_closed()
                        || latest.load(std::sync::atomic::Ordering::Relaxed) != generation
                    {
                        break;
                    }
                    let Ok(url) = media.thumbnail_url(&auth, id).await else {
                        continue;
                    };
                    let store = store.clone();
                    let image = tokio::task::spawn_blocking(move || {
                        let frame = decode::frame(&url, id).ok()?;
                        let mut jpeg = Vec::new();
                        if image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 74)
                            .encode_image(&frame)
                            .is_ok()
                            && let Err(error) = store.save_thumb(id, &jpeg)
                        {
                            log::warn!("Could not cache episode preview: {error}");
                        }
                        Some(posters::render_image(frame))
                    })
                    .await
                    .ok()
                    .flatten();
                    if let Some(image) = image
                        && tx.send((id, image)).await.is_err()
                    {
                        break;
                    }
                }
            }
            #[cfg(not(windows))]
            let _ = (missing, latest, generation, dir, store);
        });
        cx.spawn(async move |weak, cx| {
            let mut batch = Vec::with_capacity(12);
            while rx.recv_many(&mut batch, 12).await > 0 {
                if !weak
                    .update(cx, |state, cx| {
                        if state.generation != generation {
                            return false;
                        }
                        state.episode_thumbs.extend(batch.drain(..));
                        cx.notify();
                        true
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn episode_preview(&self, id: i64, number: &str, width: f32, p: Palette) -> Div {
        let frame = self.episode_thumbs.get(&id).cloned();
        let cover = if frame.is_none() {
            let title = match &self.content {
                super::Content::Title(title) => Some(&title.detail.base),
                super::Content::Watch(page) => Some(&page.title),
                _ => None,
            };
            title
                .and_then(|title| {
                    posters::title_url(title)
                        .and_then(|url| self.posters.images.get(url))
                        .or_else(|| {
                            posters::catalog_url(title).and_then(|url| self.posters.images.get(url))
                        })
                })
                .cloned()
        } else {
            None
        };
        div()
            .relative()
            .w(px(width))
            .h(px(width * 9.0 / 16.0))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .rounded(px(9.0))
            .bg(rgb(p.control))
            .text_color(rgb(p.dim))
            .when_some(cover, |preview, cover| {
                preview.child(
                    img(cover)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .rounded(px(9.0))
                        .object_fit(gpui::ObjectFit::Cover)
                        .opacity(0.55),
                )
            })
            .when(frame.is_none(), |preview| {
                preview.child(
                    div()
                        .relative()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .text_color(rgb(p.text))
                        .bg(gpui::rgba(0x0c0b11b0))
                        .child(number.to_owned()),
                )
            })
            .when_some(frame, |preview, image| {
                preview.child(
                    img(image)
                        .size_full()
                        .rounded(px(9.0))
                        .object_fit(gpui::ObjectFit::Fill),
                )
            })
    }
}

fn read_preview(path: &Path) -> Option<Arc<gpui::RenderImage>> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(2 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > 2 * 1024 * 1024 {
        return None;
    }
    posters::raster(&bytes).map(|image| posters::render_image(image.thumbnail(384, 216)))
}

#[cfg(windows)]
pub(super) mod decode;
