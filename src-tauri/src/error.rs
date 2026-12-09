//! Application-wide error type.
//!
//! Every Tauri command returns [`AppResult`]. Errors are serialised to the frontend as
//! `{ "kind": "...", "message": "..." }` (see `src/lib/ipc.ts` → `AppErrorPayload`), so the UI can
//! react to the error category (e.g. show the login dialog on `auth`).

use serde::ser::SerializeStruct;
use serde::{Serialize, Serializer};

/// Error categories shared by all backend modules.
///
/// The type is `Clone` because the request coalescing cache hands the same result to several
/// waiting callers.
#[derive(Debug, Clone, thiserror::Error, PartialEq, Eq)]
pub enum AppError {
    /// Connection failed / timed out after all retries.
    #[error("Сетевая ошибка: {0}")]
    Network(String),
    /// The server answered with a non-success status.
    #[error("Ошибка сервера {status}: {message}")]
    Http {
        /// HTTP status code.
        status: u16,
        /// Message extracted from the response body.
        message: String,
    },
    /// Missing / expired / rejected credentials.
    #[error("Требуется вход: {0}")]
    Auth(String),
    /// The anti-bot proxy returned an HTML page instead of JSON.
    #[error("Запрос отклонён защитой сайта (DDoS-Guard). Попробуйте позже.")]
    Blocked,
    /// Local filesystem problem.
    #[error("Ошибка файловой системы: {0}")]
    Io(String),
    /// Malformed JSON (from the server or from a local file).
    #[error("Некорректные данные: {0}")]
    Parse(String),
    /// Text recognition failure.
    #[error("OCR: {0}")]
    Ocr(String),
    /// Local translation model failure.
    #[error("Перевод: {0}")]
    Translate(String),
    /// Operation was cancelled by the user.
    #[error("Отменено")]
    Cancelled,
    /// Anything else, with a human readable description.
    #[error("{0}")]
    Other(String),
}

impl AppError {
    /// Short machine-readable category used by the frontend.
    ///
    /// # Returns
    /// One of `network`, `http`, `auth`, `blocked`, `io`, `parse`, `ocr`, `translate`, `cancelled`, `other`.
    pub fn kind(&self) -> &'static str {
        match self {
            AppError::Network(_) => "network",
            AppError::Http { .. } => "http",
            AppError::Auth(_) => "auth",
            AppError::Blocked => "blocked",
            AppError::Io(_) => "io",
            AppError::Parse(_) => "parse",
            AppError::Ocr(_) => "ocr",
            AppError::Translate(_) => "translate",
            AppError::Cancelled => "cancelled",
            AppError::Other(_) => "other",
        }
    }
}

impl Serialize for AppError {
    /// Serialises as `{ kind, message, status? }` for the IPC boundary.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut s = serializer.serialize_struct("AppError", 3)?;
        s.serialize_field("kind", self.kind())?;
        s.serialize_field("message", &self.to_string())?;
        let status: Option<u16> = match self {
            AppError::Http { status, .. } => Some(*status),
            _ => None,
        };
        s.serialize_field("status", &status)?;
        s.end()
    }
}

impl From<std::io::Error> for AppError {
    /// Wraps an I/O error, keeping only its description (so the error stays `Clone`).
    fn from(e: std::io::Error) -> Self {
        AppError::Io(e.to_string())
    }
}

impl From<serde_json::Error> for AppError {
    /// Wraps a JSON (de)serialisation error.
    fn from(e: serde_json::Error) -> Self {
        AppError::Parse(e.to_string())
    }
}

impl From<reqwest::Error> for AppError {
    /// Maps transport errors to [`AppError::Network`].
    fn from(e: reqwest::Error) -> Self {
        AppError::Network(e.to_string())
    }
}

impl From<tauri::Error> for AppError {
    /// Maps Tauri runtime errors (window creation etc.) to [`AppError::Other`].
    fn from(e: tauri::Error) -> Self {
        AppError::Other(e.to_string())
    }
}

/// Result alias used by every fallible backend function.
pub type AppResult<T> = Result<T, AppError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_kind_message_and_status() {
        let e = AppError::Http { status: 404, message: "nope".into() };
        let v = serde_json::to_value(&e).expect("serialize");
        assert_eq!(v["kind"], "http");
        assert_eq!(v["status"], 404);
        assert!(v["message"].as_str().unwrap_or_default().contains("nope"));
    }

    #[test]
    fn io_error_converts() {
        let e: AppError = std::io::Error::new(std::io::ErrorKind::NotFound, "x").into();
        assert_eq!(e.kind(), "io");
        let v = serde_json::to_value(&e).expect("serialize");
        assert!(v["status"].is_null());
    }
}
