//! Source-only adapter over the existing Rust engine. No Tauri commands or webview are linked.

#[path = "../../src-tauri/src/api/mod.rs"]
pub mod api;
#[path = "../../src-tauri/src/auth.rs"]
pub mod auth;
#[path = "../../src-tauri/src/error.rs"]
pub mod error;
#[path = "../../src-tauri/src/net/mod.rs"]
pub mod net;

pub mod catalog;
