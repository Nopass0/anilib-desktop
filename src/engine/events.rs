//! Abstraction over "send an event to the UI", so services do not depend on a window toolkit.

use serde_json::Value;

/// Event names available to native presenters.
pub mod names {
    /// Periodic progress of chunked media assets (`AssetProgress[]`).
    pub const MEDIA_PROGRESS: &str = "media://progress";
    /// Download list changed (`DownloadRecord[]`).
    pub const DOWNLOADS_CHANGED: &str = "downloads://changed";
    /// Login state changed (`User | null`).
    pub const AUTH_CHANGED: &str = "auth://changed";
}

/// Something that can deliver named JSON events to the UI.
pub trait EventSink: Send + Sync + 'static {
    /// Emits `event` with `payload`. Delivery failures are ignored.
    ///
    /// # Arguments
    /// * `event` – event name (see [`names`]).
    /// * `payload` – JSON payload.
    fn emit_json(&self, event: &str, payload: Value);

    /// Shows a system notification (default: no-op).
    ///
    /// # Arguments
    /// * `title` - notification title.
    /// * `body` - notification text.
    fn notify(&self, _title: &str, _body: &str) {}
}

/// Sink that drops everything (tests, headless use).
#[derive(Debug, Default, Clone, Copy)]
pub struct NullSink;

impl EventSink for NullSink {
    /// Does nothing.
    fn emit_json(&self, _event: &str, _payload: Value) {}
}
