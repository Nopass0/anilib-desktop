//! Video pipeline: chunked parallel downloader, local streaming server, prefetch and downloads.

pub mod asset;
pub mod avatar;
pub mod chunkmap;
pub mod downloads;
pub mod images;
pub mod manager;
pub mod range;
pub mod server;

pub use manager::{MediaManager, MediaTuning};
