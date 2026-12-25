//! Native browser-based AniLib account view. The application never receives a password.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use anilib_native::{
    api::{AnimeApi, models::User},
    auth::{OAUTH_CLIENT_ID, Pkce, REDIRECT_URI, Token, TokenStore, authorize_url, parse_token},
    error::{AppError, AppResult},
    media::avatar,
    net::{ApiClient, ApiConfig},
};
use gpui::{
    Context, Div, Image, ImageFormat, Render, Stateful, Window, div, img, prelude::*, px, rgb,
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
    avatar: Option<Arc<Image>>,
    avatar_work: Option<tokio::task::AbortHandle>,
}

impl SignIn {
    #[cfg(all(windows, debug_assertions))]
    pub(crate) fn capture_is_guest(&self) -> bool {
        matches!(self.phase, Phase::SignedOut)
    }

    pub(crate) fn api(&self) -> Option<&AnimeApi> {
        match &self.phase {
            Phase::SignedIn { _api, .. } => Some(_api),
            _ => None,
        }
    }

    pub(crate) fn username(&self) -> Option<&str> {
        match &self.phase {
            Phase::SignedIn { user, .. } => Some(&user.username),
            _ => None,
        }
    }

    /// Creates a signed-out view; no attempt is started and no clipboard is accessed.
    ///
    /// `guest` supplies the official token exchange transport; `runtime` runs network
    /// requests off the GPUI thread.
    pub(crate) fn new(guest: AnimeApi, runtime: Arc<tokio::runtime::Runtime>) -> Self {
        Self {
            guest, runtime, phase: Phase::SignedOut, generation: 0, notice: None,
            avatar: None, avatar_work: None,
        }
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
        if let Some(work) = self.avatar_work.take() {
            work.abort();
        }
        self.avatar = None;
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
                    Ok(Ok((user, api))) => {
                        view.load_avatar(&user, cx);
                        view.phase = Phase::SignedIn { user, _api: api };
                    }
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
    /// Load profile artwork without sharing the account client or the poster cache.
    /// The session generation and server-issued ID must still match at completion.
    fn load_avatar(&mut self, user: &User, cx: &mut Context<Self>) {
        let user = user.clone();
        let generation = self.generation;
        let id = user.id;
        let task = self.runtime.spawn(async move {
            let raster = avatar::fetch(&user).await?;
            let mut bytes = std::io::Cursor::new(Vec::new());
            image::DynamicImage::ImageRgba8(raster).write_to(&mut bytes, image::ImageFormat::Png).ok()?;
            Some(Arc::new(Image::from_bytes(ImageFormat::Png, bytes.into_inner())))
        });
        self.avatar_work = Some(task.abort_handle());
        cx.spawn(async move |weak, cx| {
            let image = task.await.ok().flatten();
            let _ = weak.update(cx, |view, cx| {
                view.finish_avatar(generation, id, image, cx);
            });
        }).detach();
    }

    /// Apply the artwork only while the exact requesting session still owns the view.
    fn finish_avatar(&mut self, generation: u64, id: i64, image: Option<Arc<Image>>, cx: &mut Context<Self>) {
        if accepts_avatar(self.generation, &self.phase, generation, id) {
            self.avatar_work = None;
            self.avatar = image;
            cx.notify();
        }
    }
}

/// Accept completion only for the signed-in account and the original login generation.
fn accepts_avatar(current_generation: u64, phase: &Phase, generation: u64, id: i64) -> bool {
    current_generation == generation
        && matches!(phase, Phase::SignedIn { user, .. } if user.id == id)
}

impl Drop for SignIn {
    fn drop(&mut self) {
        if let Some(work) = self.avatar_work.take() {
            work.abort();
        }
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
                let avatar = div().size(px(52.0)).rounded_full().overflow_hidden()
                    .flex_none().flex().items_center().justify_center().bg(rgb(0x414147))
                    .child(match &self.avatar {
                        Some(art) => img(art.clone()).size_full().rounded_full().into_any_element(),
                        None => div().text_lg().child(
                            user.username.trim().chars().next().map(|c| c.to_uppercase().to_string())
                                .unwrap_or_else(|| "А".into())
                        ).into_any_element(),
                    });
                panel = panel.child(div().flex().items_center().gap_3().child(avatar)
                        .child(div().text_lg().child(user.username.clone())))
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
    fn delayed_avatar_cannot_cross_accounts_or_login_generations() {
        let account = |id| Phase::SignedIn {
            user: User { id, username: format!("Fixture {id}"), avatar: None },
            _api: anilib_native::catalog::anonymous(ApiConfig::default()).unwrap(),
        };
        let first = account(7);
        let second = account(9);
        assert!(accepts_avatar(1, &first, 1, 7));
        assert!(!accepts_avatar(1, &second, 1, 7));
        assert!(!accepts_avatar(2, &Phase::SignedOut, 1, 7));
        assert!(!accepts_avatar(2, &Phase::Checking, 2, 7));
        assert!(!accepts_avatar(3, &first, 1, 7));
        assert!(!accepts_avatar(3, &second, 1, 7));
        assert!(accepts_avatar(3, &second, 3, 9));
    }

    /// Opens the production account view in an isolated desktop and drives its real
    /// completion handler. Requires a native display; uses no credentials or API.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires an isolated X11 display"]
    fn native_account_avatar_smoke() {
        use gpui::{App, AppContext as _, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions, size};

        fn picture(color: [u8; 4]) -> Arc<Image> {
            let mut bytes = std::io::Cursor::new(Vec::new());
            let bitmap = image::RgbaImage::from_pixel(128, 128, image::Rgba(color));
            image::DynamicImage::ImageRgba8(bitmap)
                .write_to(&mut bytes, image::ImageFormat::Png).unwrap();
            Arc::new(Image::from_bytes(ImageFormat::Png, bytes.into_inner()))
        }

        async fn await_capture(root: &std::path::Path, state: &str, executor: &gpui::BackgroundExecutor) {
            let path = root.join(state);
            for _ in 0..120 {
                if path.is_file() {
                    return;
                }
                executor.timer(Duration::from_millis(100)).await;
            }
            panic!("No screenshot acknowledgement for {state}");
        }

        let captures = std::path::PathBuf::from(
            std::env::var_os("ANILIB_TEST_AVATAR_ACK").expect("run tools/capture-avatar-smoke.sh"),
        );
        let complete = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let completed = complete.clone();
        Application::new().run(move |cx: &mut App| {
            crate::native_fonts::register(cx);
            let runtime = Arc::new(tokio::runtime::Runtime::new().unwrap());
            let api = anilib_native::catalog::anonymous(ApiConfig::default()).unwrap();
            let view = cx.new(|_| SignIn::new(api.clone(), runtime));
            let shown = view.clone();
            let bounds = Bounds::centered(None, size(px(1360.0), px(860.0)), cx);
            let fixture_window = cx.open_window(WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("AniLib Profile Fixture".into()),
                    ..Default::default()
                }),
                app_id: Some("ru.anilib.native.profile-fixture".into()),
                ..Default::default()
            }, move |window, _| {
                window.activate_window();
                shown
            }).unwrap();
            cx.activate(true);
            let executor = cx.background_executor().clone();
            let phase = move |id| Phase::SignedIn {
                user: User { id, username: format!("Тестовый профиль {id}"), avatar: None },
                _api: api.clone(),
            };
            cx.spawn(async move |cx| {
                let first = picture([225, 29, 72, 255]);
                let second = picture([14, 165, 233, 255]);
                view.update(cx, |state, cx| {
                    state.phase = phase(7);
                    state.generation = 1;
                    state.finish_avatar(1, 7, Some(first.clone()), cx);
                    assert!(state.avatar.as_ref().is_some_and(|shown| Arc::ptr_eq(shown, &first)));
                }).unwrap();
                fixture_window.update(cx, |_, window, _| {
                    window.on_next_frame(|_, _| println!("PROFILE_FIXTURE_A"));
                    window.refresh();
                }).unwrap();
                await_capture(&captures, "A", &executor).await;
                view.update(cx, |state, cx| {
                    state.cancel(cx);
                    state.generation = 3;
                    state.phase = phase(9);
                    state.finish_avatar(1, 7, Some(first.clone()), cx);
                    assert!(state.avatar.is_none());
                    state.finish_avatar(3, 9, Some(second.clone()), cx);
                    assert!(state.avatar.as_ref().is_some_and(|shown| Arc::ptr_eq(shown, &second)));
                }).unwrap();
                fixture_window.update(cx, |_, window, _| {
                    window.on_next_frame(|_, _| println!("PROFILE_FIXTURE_B"));
                    window.refresh();
                }).unwrap();
                await_capture(&captures, "B", &executor).await;
                view.update(cx, |state, cx| {
                    state.cancel(cx);
                    state.generation = 5;
                    state.phase = phase(11);
                    state.finish_avatar(3, 9, Some(second.clone()), cx);
                    state.finish_avatar(5, 11, None, cx);
                    assert!(state.avatar.is_none());
                }).unwrap();
                fixture_window.update(cx, |_, window, _| {
                    window.on_next_frame(|_, _| println!("PROFILE_FIXTURE_MISSING"));
                    window.refresh();
                }).unwrap();
                await_capture(&captures, "MISSING", &executor).await;
                view.update(cx, |state, cx| {
                    state.cancel(cx);
                    state.finish_avatar(3, 9, Some(second), cx);
                    assert!(state.avatar.is_none());
                }).unwrap();
                fixture_window.update(cx, |_, window, _| {
                    window.on_next_frame(|_, _| println!("PROFILE_FIXTURE_GUEST"));
                    window.refresh();
                }).unwrap();
                await_capture(&captures, "GUEST", &executor).await;
                completed.store(true, std::sync::atomic::Ordering::SeqCst);
                cx.update(|app| app.quit()).unwrap();
            }).detach();
        });
        assert!(complete.load(std::sync::atomic::Ordering::SeqCst));
    }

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
