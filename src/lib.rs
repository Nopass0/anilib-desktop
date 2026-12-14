//! Standalone Rust engine and native catalog adapter.

pub mod catalog;
pub mod engine;

pub use engine::{
    api, auth, checkpoints, clips, crypto, error, events, library, media, net, ocr, openings, settings,
    translate,
};
#[cfg(feature = "offline-ai")]
pub use engine::{mt, parallax};

#[cfg(test)]
#[path = "ui/caption_geometry.rs"]
mod caption_geometry;

#[cfg(test)]
#[path = "ui/tuning_steps.rs"]
mod tuning_steps;
