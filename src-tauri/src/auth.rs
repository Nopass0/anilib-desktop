//! OAuth2 (authorization code + PKCE) login and token storage.
//!
//! The site uses `client_id = 1` on `auth.lib.social`. The desktop login opens the official login
//! page in a separate webview window (the user types the password there, the app never sees it),
//! intercepts the redirect to the registered callback URL, takes the `code` and exchanges it for a
//! token pair. Tokens are stored in the app data directory and refreshed automatically.

mod session_import;
pub(crate) use session_import::import_comparison_session;

use std::path::{Path, PathBuf};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use parking_lot::RwLock;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::error::{AppError, AppResult};

/// OAuth client id of the official web client.
pub const OAUTH_CLIENT_ID: &str = "1";
/// Authorization server.
pub const AUTH_SERVER: &str = "https://auth.lib.social";
/// Callback registered for client 1; we intercept navigation to it and never load it.
pub const REDIRECT_URI: &str = "https://v5.animelib.org/ru/front/auth/oauth/callback";
/// Maximum input size for a comparison session (UTF-8 bytes).
pub const MAX_SESSION_BYTES: usize = 64 * 1024;

/// Stored OAuth token pair (same layout as the website's `localStorage["auth"].token`).
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Token {
    /// Usually `Bearer`.
    pub token_type: String,
    /// Lifetime in seconds (0 = unknown).
    pub expires_in: i64,
    /// Access token sent as `Authorization: Bearer …`.
    pub access_token: String,
    /// Refresh token (may be empty).
    pub refresh_token: String,
    /// Unix milliseconds when the pair was issued.
    pub timestamp: i64,
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token([redacted])")
    }
}

impl Token {
    /// Whether the access token expires within `skew_ms` of `now_ms`.
    ///
    /// # Arguments
    /// * `now_ms` – current unix time in milliseconds.
    /// * `skew_ms` – safety margin.
    ///
    /// # Returns
    /// `false` when the lifetime is unknown.
    pub fn is_expired(&self, now_ms: i64, skew_ms: i64) -> bool {
        self.expires_in > 0 && self.timestamp + self.expires_in * 1000 - skew_ms <= now_ms
    }
}

/// Current unix time in milliseconds.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Finds a token object anywhere inside arbitrary JSON (raw `localStorage["auth"]`, `{token:{…}}`,
/// a bare token or an OAuth server response).
///
/// # Arguments
/// * `raw` – parsed JSON.
///
/// # Returns
/// Normalised token; `timestamp` defaults to now.
///
/// # Errors
/// [`AppError::Parse`] if no object with a string `access_token` exists.
pub fn parse_token(raw: &Value) -> AppResult<Token> {
    /// Depth-first search for the first object that has `access_token`.
    fn find(v: &Value) -> Option<&serde_json::Map<String, Value>> {
        match v {
            Value::Object(m) if m.get("access_token").is_some_and(Value::is_string) => Some(m),
            Value::Object(m) => m.values().find_map(find),
            Value::Array(a) => a.iter().find_map(find),
            _ => None,
        }
    }
    let m = find(raw).ok_or_else(|| AppError::Parse("в JSON нет access_token".into()))?;
    let s = |k: &str| m.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
    let n = |k: &str| m.get(k).and_then(|v| v.as_i64().or_else(|| v.as_str()?.parse().ok()));
    Ok(Token {
        token_type: Some(s("token_type")).filter(|t| !t.is_empty()).unwrap_or_else(|| "Bearer".into()),
        expires_in: n("expires_in").unwrap_or(0),
        access_token: s("access_token"),
        refresh_token: s("refresh_token"),
        timestamp: n("timestamp").unwrap_or_else(now_ms),
    })
}

/// Thread-safe token holder persisted to a JSON file.
#[derive(Debug)]
pub struct TokenStore {
    token: RwLock<Option<Token>>,
    path: Option<PathBuf>,
}

impl TokenStore {
    /// Creates an in-memory store (used by tests).
    ///
    /// # Arguments
    /// * `token` – initial token.
    pub fn memory(token: Option<Token>) -> Self {
        Self { token: RwLock::new(token), path: None }
    }

    /// Loads the store from `path` (missing or broken file → logged out).
    ///
    /// # Arguments
    /// * `path` – JSON file location, normally `<app data>/auth.json`.
    pub fn load(path: &Path) -> Self {
        let token = std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| parse_token(&v).ok());
        Self { token: RwLock::new(token), path: Some(path.to_owned()) }
    }

    /// Current token (clone).
    pub fn get(&self) -> Option<Token> {
        self.token.read().clone()
    }

    /// Replaces (or clears) the token and writes it to disk.
    ///
    /// # Arguments
    /// * `token` – new token; `None` logs out and deletes the file.
    ///
    /// # Errors
    /// [`AppError::Io`] when the file cannot be written.
    pub fn set(&self, token: Option<Token>) -> AppResult<()> {
        *self.token.write() = token.clone();
        if let Some(path) = &self.path {
            match token {
                Some(t) => {
                    if let Some(dir) = path.parent() {
                        std::fs::create_dir_all(dir)?;
                    }
                    std::fs::write(path, serde_json::to_vec_pretty(&serde_json::json!({ "token": t }))?)?;
                }
                None => {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
        Ok(())
    }
}

/// PKCE material for one login attempt.
#[derive(Debug, Clone)]
pub struct Pkce {
    /// Secret verifier (sent only in the token exchange).
    pub verifier: String,
    /// `base64url(sha256(verifier))`.
    pub challenge: String,
    /// Anti-CSRF state echoed back by the server.
    pub state: String,
}

impl Pkce {
    /// Generates fresh random PKCE material.
    pub fn generate() -> Self {
        let mut v = [0u8; 64];
        rand::thread_rng().fill_bytes(&mut v);
        let mut s = [0u8; 20];
        rand::thread_rng().fill_bytes(&mut s);
        let verifier = URL_SAFE_NO_PAD.encode(v);
        Self { challenge: challenge_for(&verifier), verifier, state: hex(&s) }
    }
}

/// Computes the S256 PKCE challenge.
///
/// # Arguments
/// * `verifier` – code verifier.
///
/// # Returns
/// `base64url_nopad(sha256(verifier))`.
pub fn challenge_for(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

/// Lower-case hex encoding.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Builds the URL of the official login/consent page.
///
/// # Arguments
/// * `pkce` – PKCE material of this attempt.
///
/// # Returns
/// Absolute authorize URL.
pub fn authorize_url(pkce: &Pkce) -> String {
    let mut u = url::Url::parse(AUTH_SERVER).expect("static url").join("/auth/oauth/authorize").expect("static path");
    u.query_pairs_mut()
        .append_pair("scope", "")
        .append_pair("client_id", OAUTH_CLIENT_ID)
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", REDIRECT_URI)
        .append_pair("state", &pkce.state)
        .append_pair("code_challenge", &pkce.challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("prompt", "consent");
    u.into()
}

/// Outcome of inspecting a navigation inside the login window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallbackOutcome {
    /// Not the callback – let the webview continue.
    NotCallback,
    /// Callback with a valid code.
    Code(String),
    /// Callback carrying an error or a mismatching state.
    Error(String),
}

/// Checks whether `url` is the OAuth callback and extracts the code.
///
/// # Arguments
/// * `url` – URL the login webview is about to open.
/// * `expected_state` – state generated for this attempt.
pub fn inspect_callback(url: &url::Url, expected_state: &str) -> CallbackOutcome {
    let target = url::Url::parse(REDIRECT_URI).expect("static url");
    if url.host_str() != target.host_str() || url.path() != target.path() {
        return CallbackOutcome::NotCallback;
    }
    let get = |k: &str| url.query_pairs().find(|(n, _)| n == k).map(|(_, v)| v.into_owned());
    if let Some(err) = get("error") {
        return CallbackOutcome::Error(get("error_description").unwrap_or(err));
    }
    if get("state").as_deref() != Some(expected_state) {
        return CallbackOutcome::Error("state не совпадает".into());
    }
    match get("code") {
        Some(c) if !c.is_empty() => CallbackOutcome::Code(c),
        _ => CallbackOutcome::Error("сервер не вернул code".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_nested_local_storage_dump() {
        let raw = json!({"auth": {"id": 1}, "token": {"access_token": "A", "refresh_token": "R", "expires_in": "3600", "timestamp": 10}});
        let t = parse_token(&raw).expect("token");
        assert_eq!(t.access_token, "A");
        assert_eq!(t.refresh_token, "R");
        assert_eq!(t.expires_in, 3600);
        assert_eq!(t.timestamp, 10);
        assert_eq!(t.token_type, "Bearer");
        assert!(parse_token(&json!({"x": 1})).is_err());
    }

    #[test]
    fn expiry_respects_skew_and_unknown_lifetime() {
        let t = Token { token_type: "Bearer".into(), expires_in: 100, access_token: "a".into(), refresh_token: "".into(), timestamp: 0 };
        assert!(!t.is_expired(30_000, 60_000));
        assert!(t.is_expired(50_000, 60_000));
        assert!(!Token { expires_in: 0, ..t }.is_expired(i64::MAX, 0));
    }

    #[test]
    fn pkce_challenge_matches_rfc7636_example() {
        // RFC 7636 appendix B.
        assert_eq!(challenge_for("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        let p = Pkce::generate();
        assert_eq!(p.challenge, challenge_for(&p.verifier));
        assert_eq!(p.state.len(), 40);
    }

    #[test]
    fn authorize_url_has_pkce_params() {
        let p = Pkce { verifier: "v".into(), challenge: "c".into(), state: "s".into() };
        let u = url::Url::parse(&authorize_url(&p)).expect("url");
        let q: std::collections::HashMap<_, _> = u.query_pairs().into_owned().collect();
        assert_eq!(q["client_id"], "1");
        assert_eq!(q["code_challenge"], "c");
        assert_eq!(q["code_challenge_method"], "S256");
        assert_eq!(q["redirect_uri"], REDIRECT_URI);
    }

    #[test]
    fn inspects_callback_urls() {
        let ok = url::Url::parse(&format!("{REDIRECT_URI}?code=XYZ&state=s1")).expect("url");
        assert_eq!(inspect_callback(&ok, "s1"), CallbackOutcome::Code("XYZ".into()));
        assert!(matches!(inspect_callback(&ok, "other"), CallbackOutcome::Error(_)));
        let denied = url::Url::parse(&format!("{REDIRECT_URI}?error=access_denied")).expect("url");
        assert!(matches!(inspect_callback(&denied, "s1"), CallbackOutcome::Error(_)));
        let other = url::Url::parse("https://auth.lib.social/login").expect("url");
        assert_eq!(inspect_callback(&other, "s1"), CallbackOutcome::NotCallback);
    }

    #[test]
    fn store_persists_and_clears() {
        let dir = tempfile::tempdir().expect("tmp");
        let path = dir.path().join("auth.json");
        let s = TokenStore::load(&path);
        assert!(s.get().is_none());
        let t = Token { token_type: "Bearer".into(), expires_in: 1, access_token: "a".into(), refresh_token: "r".into(), timestamp: 5 };
        s.set(Some(t.clone())).expect("set");
        assert_eq!(TokenStore::load(&path).get(), Some(t));
        s.set(None).expect("clear");
        assert!(!path.exists());
    }
}
