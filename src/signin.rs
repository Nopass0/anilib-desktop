//! Native browser-based AniLib account view. The application never receives a password.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use anilib_native::{
    api::{AnimeApi, models::User},
    auth::{OAUTH_CLIENT_ID, Pkce, REDIRECT_URI, Token, TokenStore, authorize_url, parse_token},
    error::{AppError, AppResult},
    net::{ApiClient, ApiConfig},
};
use gpui::{
    Context, Div, Render, Stateful, Window, div, prelude::*, px, rgb,
};
use url::Url;

const ATTEMPT_TTL: Duration = Duration::from_secs(10 * 60);
const MAX_CALLBACK_BYTES: usize = 8192;
const MAX_SESSION_BYTES: usize = 32 * 1024;

struct Attempt {
    pkce: Pkce,
    opened: Instant,
}

enum Phase {
    SignedOut,
    Waiting(Attempt),
    Checking,
    SignedIn { user: User, _api: AnimeApi },
}

/// Independent native account page. Its authenticated client and cache live only in memory and
/// are separate from the shell's anonymous catalog client.
pub(crate) struct SignIn {
    guest: AnimeApi,
    runtime: Arc<tokio::runtime::Runtime>,
    phase: Phase,
    generation: u64,
    notice: Option<&'static str>,
}

impl SignIn {
    /// Creates a signed-out view; no attempt is started and no clipboard is accessed.
    ///
    /// `guest` supplies the official token exchange transport; `runtime` runs network
    /// requests off the GPUI thread.
    pub(crate) fn new(guest: AnimeApi, runtime: Arc<tokio::runtime::Runtime>) -> Self {
        Self { guest, runtime, phase: Phase::SignedOut, generation: 0, notice: None }
    }

    /// Start a fresh PKCE transaction and hand the official consent page to the default browser.
    fn begin(&mut self, cx: &mut Context<Self>) {
        let pkce = Pkce::generate();
        let url = authorize_url(&pkce);
        self.generation = self.generation.wrapping_add(1);
        self.phase = Phase::Waiting(Attempt { pkce, opened: Instant::now() });
        self.notice = None;
        cx.open_url(&url);
        cx.notify();
    }

    /// Cancel a pending attempt or drop the active in-memory authenticated client.
    ///
    /// Pending completion handlers cannot restore a canceled session. This does not log the
    /// user out of the external browser.
    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.generation = self.generation.wrapping_add(1);
        self.phase = Phase::SignedOut;
        self.notice = None;
        cx.notify();
    }

    /// Read clipboard text only after the explicit button click; let users retry invalid text.
    ///
    /// The URL is not rendered, copied back, logged, or stored on disk. A valid callback is
    /// consumed once, then the authenticated profile is verified before showing success.
    fn paste_callback(&mut self, cx: &mut Context<Self>) {
        let Phase::Waiting(attempt) = &self.phase else { return };
        if attempt.opened.elapsed() >= ATTEMPT_TTL {
            self.phase = Phase::SignedOut;
            self.notice = Some("Срок ожидания истёк. Начните вход заново.");
            cx.notify();
            return;
        }
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            self.notice = Some("Скопируйте полную ссылку из адресной строки браузера.");
            cx.notify();
            return;
        };
        let code = match callback_code(&text, &attempt.pkce.state) {
            Ok(code) => code,
            Err(message) => {
                self.notice = Some(message);
                cx.notify();
                return;
            }
        };
        let phase = std::mem::replace(&mut self.phase, Phase::Checking);
        let Phase::Waiting(attempt) = phase else { unreachable!("validated pending attempt") };
        let guest = self.guest.clone();
        let task = self.runtime.spawn(async move {
            verify_session(&guest, &attempt.pkce.verifier, &code, ApiConfig::default()).await
        });
        self.finish_check(task, cx);
    }

    /// Import an explicitly pasted AniLib export after validating only its token fields.
    fn paste_session(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.phase, Phase::SignedOut) {
            return;
        }
        let token = cx.read_from_clipboard().and_then(|item| item.text())
            .and_then(|text| session_token(&text).ok());
        let Some(token) = token else {
            self.notice = Some("В буфере нет подходящего JSON сессии AniLib (до 32 КБ).");
            cx.notify();
            return;
        };
        self.generation = self.generation.wrapping_add(1);
        self.phase = Phase::Checking;
        let task = self.runtime.spawn(async move {
            verify_profile(token, ApiConfig::default()).await
        });
        self.finish_check(task, cx);
    }

    /// Show only an identity verified by the service; disregard results canceled by the user.
    fn finish_check(
        &mut self,
        task: tokio::task::JoinHandle<AppResult<(User, AnimeApi)>>,
        cx: &mut Context<Self>,
    ) {
        let generation = self.generation;
        self.notice = None;
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |view, cx| {
                if view.generation != generation || !matches!(view.phase, Phase::Checking) {
                    return;
                }
                match result {
                    Ok(Ok((user, api))) => view.phase = Phase::SignedIn { user, _api: api },
                    Ok(Err(err)) => {
                        view.phase = Phase::SignedOut;
                        view.notice = Some(match err.kind() {
                            "auth" => "Сервис не подтвердил вход. Возможно, код или сессия истекли.",
                            _ => "Не удалось проверить вход. Проверьте подключение и попробуйте ещё раз.",
                        });
                    }
                    Err(_) => {
                        view.phase = Phase::SignedOut;
                        view.notice = Some("Не удалось завершить проверку. Начните вход заново.");
                    }
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }
}

/// Validate an exact HTTPS callback before accepting its single-use code.
///
/// The callback must contain exactly one matching state and one nonempty code. URL fragments,
/// credentials, foreign ports/origins and duplicates are rejected even if the text contains a
/// matching state. Errors are fixed messages to avoid exposing URL/query contents.
fn callback_code(text: &str, expected_state: &str) -> Result<String, &'static str> {
    const NOT_CALLBACK: &str = "Нужна полная ссылка возврата AniLib с кодом, а не пароль или токен.";
    const WRONG_STATE: &str = "Ссылка не относится к этой попытке входа. Откройте вход заново.";
    const CANCELED: &str = "Сайт не выдал разрешение на вход. Начните вход заново.";
    let text = text.trim();
    if text.len() > MAX_CALLBACK_BYTES || text.chars().any(char::is_control) {
        return Err(NOT_CALLBACK);
    }
    let callback = Url::parse(text).map_err(|_| NOT_CALLBACK)?;
    let official = Url::parse(REDIRECT_URI).expect("static AniLib callback");
    if callback.origin() != official.origin()
        || callback.path() != official.path()
        || !callback.username().is_empty()
        || callback.password().is_some()
        || callback.fragment().is_some()
    {
        return Err(NOT_CALLBACK);
    }
    let mut state = None;
    let mut code = None;
    let mut denied = false;
    for (key, value) in callback.query_pairs() {
        match key.as_ref() {
            "state" => {
                if state.replace(value).is_some() { return Err(WRONG_STATE); }
            }
            "code" => {
                if code.replace(value).is_some() { return Err(NOT_CALLBACK); }
            }
            "error" => denied = true,
            _ => {}
        }
    }
    if state.as_deref() != Some(expected_state) || expected_state.is_empty() {
        return Err(WRONG_STATE);
    }
    if denied {
        return Err(CANCELED);
    }
    code.filter(|value| !value.trim().is_empty() && !value.chars().any(char::is_control))
        .map(|v| v.into_owned())
        .ok_or(NOT_CALLBACK)
}

/// Exchange a validated code over the official transport and verify the issued identity.
///
/// `guest` exchanges the code without changing its token state. `profile_config` specifies
/// the transport for the isolated authenticated client (production defaults in the account view).
/// Returns a verified profile and its in-memory client; any error drops both without affecting
/// the anonymous catalog.
async fn verify_session(
    guest: &AnimeApi,
    verifier: &str,
    code: &str,
    profile_config: ApiConfig,
) -> AppResult<(User, AnimeApi)> {
    let token = guest.client().token_request(serde_json::json!({
        "grant_type": "authorization_code",
        "client_id": OAUTH_CLIENT_ID,
        "redirect_uri": REDIRECT_URI,
        "code_verifier": verifier,
        "code": code,
    })).await?;
    verify_profile(token, profile_config).await
}

/// Verify a token pair in an isolated client, using identity only from AniLib.
async fn verify_profile(token: Token, profile_config: ApiConfig) -> AppResult<(User, AnimeApi)> {
    if token.access_token.trim().is_empty() {
        return Err(AppError::Auth("Пустой токен".into()));
    }
    let client = AnimeApi::new(Arc::new(ApiClient::new(
        profile_config,
        Arc::new(TokenStore::memory(Some(token))),
    )?));
    let user = client.me().await?;
    if user.id <= 0 || user.username.trim().is_empty() {
        return Err(AppError::Auth("Сервис не подтвердил профиль".into()));
    }
    Ok((user, client))
}

/// Parse only the credential object and ignore supplied profile, history and other blob fields.
/// Cap data before parsing and reject invalid header values or timestamps that can overflow.
fn session_token(text: &str) -> AppResult<Token> {
    let invalid = || AppError::Auth("Некорректный JSON сессии".into());
    if text.len() > MAX_SESSION_BYTES {
        return Err(invalid());
    }
    let value: serde_json::Value = serde_json::from_str(text).map_err(|_| invalid())?;
    let candidate = value.get("token").unwrap_or(&value);
    if !candidate.get("access_token").is_some_and(serde_json::Value::is_string) {
        return Err(invalid());
    }
    let token = parse_token(candidate).map_err(|_| invalid())?;
    let invalid_credential = |secret: &str| secret.bytes().any(|b| !(0x21..=0x7e).contains(&b));
    if !token.token_type.eq_ignore_ascii_case("bearer")
        || token.access_token.is_empty()
        || invalid_credential(&token.access_token)
        || invalid_credential(&token.refresh_token)
        || token.expires_in < 0
        || token.timestamp < 0
        || token.expires_in.checked_mul(1000)
            .and_then(|ms| token.timestamp.checked_add(ms)).is_none()
    {
        return Err(invalid());
    }
    Ok(token)
}

/// Construct a themed button with a distinct hover treatment and stable event ID.
fn button(
    id: &'static str,
    label: &'static str,
    primary: bool,
    activate: fn(&mut SignIn, &mut Context<SignIn>),
    cx: &mut Context<SignIn>,
) -> Stateful<Div> {
    div().id(id).tab_index(0)
        .cursor_pointer().rounded(px(8.)).px_3().py_2()
        .bg(rgb(if primary { 0xf4f4f5 } else { 0x333335 }))
        .text_color(rgb(if primary { 0x1f1f1f } else { 0xf4f4f5 }))
        .hover(|el| el.bg(rgb(if primary { 0xe6e4ff } else { 0x3b3b3d })))
        .focus(|el| el.border_1().border_color(rgb(0x9a96ff)))
        .on_click(cx.listener(move |view, _, _, cx| activate(view, cx)))
        .on_key_down(cx.listener(move |view, event: &gpui::KeyDownEvent, _, cx| {
            if !event.is_held && matches!(event.keystroke.key.as_str(), "enter" | "space") {
                cx.stop_propagation();
                activate(view, cx);
            }
        }))
        .child(label)
}

impl Render for SignIn {
    /// Render state-specific controls without reading the network, clipboard or filesystem.
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let heading = match self.phase {
            Phase::SignedIn { .. } => "Вы вошли в AniLib",
            _ => "Вход в AniLib",
        };
        let mut panel = div().flex().flex_col().gap_3().p(px(22.0)).w_full().max_w(px(440.0))
            .rounded(px(12.)).border_1().border_color(rgb(0x373739))
            .bg(rgb(0x262628)).text_color(rgb(0xf4f4f5))
            .child(div().text_size(px(20.0)).font_weight(gpui::FontWeight::SEMIBOLD).child(heading));
        let mut actions = div().flex().flex_row().flex_wrap().gap_2().tab_group();
        match &self.phase {
            Phase::SignedOut => {
                panel = panel
                    .child(div().text_sm().child("Вход откроется на официальном сайте в браузере."))
                    .child(div().text_sm().child("Пароль в приложении не вводится."))
                    .child(div().text_sm().text_color(rgb(0xa9a9ae)).child("Сессия хранится только до закрытия приложения."));
                panel = panel.child(div().text_sm().text_color(rgb(0xa9a9ae))
                    .child("Если у вас уже есть JSON сессии AniLib, можно вставить его из буфера. Никому его не отправляйте."));
                actions = actions
                    .child(button("signin-start", "Открыть страницу входа", true, Self::begin, cx))
                    .child(button("signin-session", "Вставить JSON сессии", false, Self::paste_session, cx));
            }
            Phase::Waiting(_) => {
                panel = panel
                    .child(div().text_sm().child("Скопируйте полную ссылку возврата AniLib из браузера."))
                    .child(div().text_sm().child("В адресе должны остаться code и state."))
                    .child(div().text_sm().text_color(rgb(0xa9a9ae)).child("Если адрес изменился, начните вход заново."))
                    .child(div().text_sm().text_color(rgb(0xa9a9ae)).child("Не вставляйте пароль или токен."));
                actions = actions
                    .child(button("signin-paste", "Вставить ссылку и войти", true, Self::paste_callback, cx))
                    .child(button("signin-cancel", "Отмена", false, Self::cancel, cx));
            }
            Phase::Checking => {
                panel = panel.child("Проверяем профиль AniLib…");
                actions = actions.child(button("signin-cancel", "Отмена", false, Self::cancel, cx));
            }
            Phase::SignedIn { user, .. } => {
                panel = panel.child(div().text_lg().child(user.username.clone()))
                    .child(div().text_sm().text_color(rgb(0xa9a9ae)).child("Выход здесь не завершает сессию в браузере."));
                actions = actions.child(button("signin-logout", "Выйти из приложения", false, Self::cancel, cx));
            }
        }
        if let Some(message) = self.notice {
            panel = panel.child(div().text_sm().text_color(rgb(0xff7a8a)).child(message));
        }
        div().w_full().child(panel.child(actions))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_matching_exact_https_callback() {
        let correct = format!("{REDIRECT_URI}?state=local-state&code=c%2Bo");
        assert_eq!(callback_code(&correct, "local-state"), Ok("c+o".into()));
        assert!(callback_code(&correct, "different").is_err());
        assert!(callback_code("code-only", "local-state").is_err());
        for invalid in [
            correct.replace("https:", "http:"),
            correct.replace("v5.animelib.org", "v5.animelib.org.example"),
            correct.replace("v5.animelib.org", "v5.animelib.org:444"),
            correct.replace("v5.animelib.org", "user@v5.animelib.org"),
            format!("{correct}#fragment"),
            format!("{correct}&state=local-state"),
            format!("{correct}&code=two"),
            format!("{correct}&error=access_denied"),
            format!("{REDIRECT_URI}?state=local-state&code=%0Acode"),
            format!("{REDIRECT_URI}?state=local-state&code=%20"),
            format!("{REDIRECT_URI}?state=local-state&code={}", "x".repeat(8192)),
        ] {
            assert!(callback_code(&invalid, "local-state").is_err());
        }
    }
    #[tokio::test]
    async fn verifies_profile_in_an_isolated_client() {
        use axum::{
            Json, Router,
            http::{HeaderMap, StatusCode},
            routing::{get, post},
        };
        use serde_json::{Value, json};

        let app = Router::new()
            .route("/auth/oauth/token", post(|Json(grant): Json<Value>| async move {
                assert_eq!(grant["grant_type"], "authorization_code");
                assert_eq!(grant["redirect_uri"], REDIRECT_URI);
                assert_eq!(grant["code_verifier"], "fixture-verifier");
                Json(json!({
                    "access_token": grant["code"],
                    "expires_in": 3600
                }))
            }))
            .route("/auth/me", get(|headers: HeaderMap| async move {
                if headers.get("authorization").and_then(|v| v.to_str().ok()) == Some("Bearer fixture-accepted") {
                    return (StatusCode::OK, Json(json!({"data": {"id": 7, "username": "Test AniLib"}})));
                }
                (StatusCode::UNAUTHORIZED, Json(json!({})))
            }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let config = ApiConfig {
            base_url: format!("http://{}", listener.local_addr().unwrap()),
            retries: 0,
            ..ApiConfig::default()
        };
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let guest = anilib_native::catalog::anonymous(config.clone()).unwrap();
        let verified = verify_session(&guest, "fixture-verifier", "fixture-accepted", config.clone()).await.unwrap();
        assert_eq!(verified.0.id, 7);
        assert_eq!(verified.0.username, "Test AniLib");
        assert!(verified.1.client().tokens().get().is_some());
        assert!(guest.client().tokens().get().is_none());
        assert!(verify_session(&guest, "fixture-verifier", "fixture-denied", config.clone()).await.is_err());
        assert!(guest.client().tokens().get().is_none());
        let imported = session_token(&json!({
            "token": {"token_type": "Bearer", "access_token": "fixture-accepted",
                      "refresh_token": "example-refresh", "expires_in": 3600, "timestamp": anilib_native::auth::now_ms()},
            "auth": {"id": 99, "username": "Forged clipboard name"},
            "prevUrl": "/test", "timestamp": 101
        }).to_string()).unwrap();
        let (profile, _) = verify_profile(imported, config.clone()).await.unwrap();
        assert_eq!((profile.id, profile.username.as_str()), (7, "Test AniLib"));
        assert!(guest.client().tokens().get().is_none());
        let invalid = session_token(r#"{"token":{"access_token":"fixture-denied"}}"#).unwrap();
        assert!(verify_profile(invalid, config).await.is_err());
        task.abort();
    }

    #[test]
    fn rejects_oversized_nested_non_bearer_and_unsafe_session_values() {
        for bad in [
            r#"{"auth":{"access_token":"not-a-session"}}"#,
            r#"{"token":{"access_token":" "}}"#,
            r#"{"token":{"access_token":"a\nb"}}"#,
            r#"{"token":{"access_token":"a","token_type":"Basic"}}"#,
            r#"{"token":{"access_token":"a","timestamp":9223372036854775807,"expires_in":1}}"#,
        ] {
            assert!(session_token(bad).is_err());
        }
        assert!(session_token(&" ".repeat(MAX_SESSION_BYTES + 1)).is_err());
    }

}
