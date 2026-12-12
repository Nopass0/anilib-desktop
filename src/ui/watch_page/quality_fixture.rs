//! Windows test-only loopback fixture for the ordinary watch source resolver.

use std::{path::Path, sync::Arc};

use anilib_native::{
    api::models::VideoQuality,
    error::{AppError, AppResult},
    events::NullSink,
    media::{MediaManager, MediaTuning, server},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};

use super::{Media, Source};

const PLAYER: i64 = 29;
const TEAM: &str = "Local quality fixture";
const LOW_ID: &str = "fixture-quality-low";
const HIGH_ID: &str = "fixture-quality-high";

/// Ready, in-process loopback URLs. Never built into the application.
pub(super) struct Sources([String; 2]);

impl Sources {
    pub(super) fn resolve(&self, source: &Source) -> AppResult<String> {
        let found = if source.player_id == PLAYER && source.team == TEAM && source.domain.is_none() {
            match (source.quality.href.as_str(), source.quality.quality) {
                (LOW_ID, 54) => Some(&self.0[0]),
                (HIGH_ID, 90) => Some(&self.0[1]),
                _ => None,
            }
        } else {
            None
        };
        found.cloned().ok_or_else(|| AppError::Other("Unknown local quality fixture".into()))
    }
}

pub(super) async fn media(scratch: &Path) -> AppResult<(Media, [Source; 2])> {
    let manager = MediaManager::new(
        scratch.join("cache"),
        scratch.join("downloads"),
        &scratch.join("index.json"),
        MediaTuning::default(),
        Arc::new(NullSink),
    );
    server::start(manager.clone()).await?;
    let register = |id, encoded: &str| -> AppResult<String> {
        let raw: String = encoded.lines().collect();
        let bytes = STANDARD.decode(raw).map_err(|e| AppError::Other(e.to_string()))?;
        let path = scratch.join(format!("{id}.mp4"));
        std::fs::write(&path, bytes).map_err(|e| AppError::Other(e.to_string()))?;
        manager.register_file(id, path)
            .ok_or_else(|| AppError::Other("The local media server is not ready".into()))
    };
    let low = register(LOW_ID, include_str!("../../../tests/fixtures/quality-low.mp4.b64"))?;
    let high = register(HIGH_ID, include_str!("../../../tests/fixtures/quality-high.mp4.b64"))?;
    let make_source = |id: &str, height| Source {
        player_id: PLAYER,
        team: TEAM.to_string(),
        domain: None,
        quality: VideoQuality { href: id.to_owned(), quality: height, ..Default::default() },
    };
    let ready = tokio::sync::OnceCell::new();
    ready.set(()).expect("new test cell");
    let media = Media {
        manager: Some(manager),
        started: Arc::new(ready),
        records: Arc::new(tokio::sync::OnceCell::new()),
        quality_fixture: Some(Arc::new(Sources([low, high]))),
    };
    Ok((media, [make_source(LOW_ID, 54), make_source(HIGH_ID, 90)]))
}
