//! Temporary comparison sessions: a validated bearer, no refresh, no file writes.

use std::sync::Arc;

use serde_json::Value;

use super::{now_ms, Token, TokenStore, MAX_SESSION_BYTES};
use crate::api::{models::User, AnimeApi};
use crate::error::{AppError, AppResult};
use crate::net::{ApiClient, CachePolicy, Query};

pub(crate) async fn import_comparison_session(api: &AnimeApi, input: String) -> AppResult<User> {
    let token = parse_comparison_session(&input)?;
    drop(input);
    let probe = Arc::new(ApiClient::comparison(Arc::new(TokenStore::memory(Some(token))))?);
    activate_verified_comparison(api, probe).await
}

async fn activate_verified_comparison(api: &AnimeApi, client: Arc<ApiClient>) -> AppResult<User> {
    let me = client.get::<User>("/auth/me", &Query::new(), CachePolicy::NoStore).await
        .map_err(|e| match e {
            AppError::Auth(_) | AppError::Http { status: 403, .. } => {
                AppError::Auth("AniLib отклонил токен. Проверьте, что он ещё действует".into())
            }
            _ => AppError::Auth("Не удалось подтвердить профиль через AniLib".into()),
        })?.data;
    if me.id <= 0 || me.username.trim().is_empty() {
        return Err(AppError::Auth("AniLib не подтвердил профиль".into()));
    }
    api.set_comparison(Some(client));
    Ok(me)
}

/// Takes a raw bearer or the root / `token` object of an AniLib session JSON.
pub(crate) fn parse_comparison_session(input: &str) -> AppResult<Token> {
    let invalid = || AppError::Auth("Введите токен доступа или корректный JSON сессии AniLib".into());
    if input.len() > MAX_SESSION_BYTES {
        return Err(invalid());
    }

    let text = input.trim();
    let parsed;
    let secret = if text.starts_with('{') {
        parsed = serde_json::from_str::<Value>(text).map_err(|_| invalid())?;
        let candidate = parsed.get("token").unwrap_or(&parsed);
        if let Some(kind) = candidate.get("token_type") {
            if !kind.as_str().is_some_and(|s| s.eq_ignore_ascii_case("bearer")) {
                return Err(invalid());
            }
        }
        candidate.get("access_token").and_then(Value::as_str).ok_or_else(invalid)?
    } else {
        text
    };

    // RFC 6750 bearer alphabet; '=' padding is allowed only at the end.
    let bearer = secret.trim_end_matches('=');
    if bearer.is_empty()
        || !bearer.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._~+/".contains(&b))
    {
        return Err(invalid());
    }
    // Discard refresh credentials and claimed lifetime/identity. A comparison must never
    // rotate shared web credentials, and only /auth/me can confirm who is signed in.
    Ok(Token {
        token_type: "Bearer".into(),
        access_token: secret.into(),
        refresh_token: String::new(),
        expires_in: 0,
        timestamp: now_ms(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{http::{header, HeaderMap, StatusCode}, response::IntoResponse, routing::get, Json, Router};
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn parses_only_the_bearer_and_ignores_claimed_identity_and_refresh() {
        for input in [
            "  example.synthetic==  ",
            r#"{"access_token":"example.synthetic==","token_type":"bearer"}"#,
            r#"{"token":{"access_token":"example.synthetic==","refresh_token":"not-used"},"auth":{"id":999,"username":"Unverified"}}"#,
        ] {
            let t = parse_comparison_session(input).expect("valid fixture");
            assert!(t.access_token == "example.synthetic==");
            assert!(t.refresh_token.is_empty());
            assert_eq!(t.expires_in, 0);
            assert!(!format!("{t:?}").contains(&t.access_token));
        }
        for input in [
            "",
            "bearer another-value",
            "nonasciiñ",
            "a=b",
            "a\r\nb",
            r#"{"auth":{"access_token":"nested"}} "#,
            r#"{"token":{"access_token":"one\ntwo"}}"#,
            r#"{"token":{"access_token":"one","token_type":"Basic"}}"#,
            r#"{"token":{"access_token":2}}"#,
        ] {
            assert!(parse_comparison_session(input).is_err());
        }
        assert!(parse_comparison_session(&"x".repeat(MAX_SESSION_BYTES + 1)).is_err());
    }

    #[tokio::test]
    async fn locally_verifies_identity_preserves_current_session_on_failure_and_refuses_redirects() {
        let followed = Arc::new(AtomicUsize::new(0));
        let app = Router::new()
            .route("/api/auth/me", get(|headers: HeaderMap| async move {
                match headers.get(header::AUTHORIZATION).and_then(|h| h.to_str().ok()) {
                    Some("Bearer fixture-good") => Json(json!({"data": {"id": 42, "username": "Verified account"}})).into_response(),
                    Some("Bearer fixture-bad-profile") => Json(json!({"data": {"id": 0, "username": "Fake"}})).into_response(),
                    Some("Bearer fixture-move") => (StatusCode::TEMPORARY_REDIRECT, [(header::LOCATION, "/trap")]).into_response(),
                    _ => (StatusCode::UNAUTHORIZED, "server-controlled diagnostic").into_response(),
                }
            }))
            .route("/trap", get({
                let followed = followed.clone();
                move || {
                    let followed = followed.clone();
                    async move { followed.fetch_add(1, Ordering::SeqCst); StatusCode::NO_CONTENT }
                }
            }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let config = crate::net::ApiConfig {
            base_url: format!("http://{}/api", listener.local_addr().unwrap()),
            retries: 0,
            ..Default::default()
        };
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let profile_dir = tempfile::tempdir().unwrap();
        let auth_path = profile_dir.path().join("auth.json");
        let regular_store = Arc::new(TokenStore::load(&auth_path));
        let regular = Arc::new(ApiClient::new(config.clone(), regular_store.clone()).unwrap());
        let api = AnimeApi::new(regular.clone());
        let comparison = |input: &str| {
            let token = parse_comparison_session(input).unwrap();
            Arc::new(ApiClient::comparison_with_config(Arc::new(TokenStore::memory(Some(token))), config.clone()).unwrap())
        };

        let err = activate_verified_comparison(&api, comparison("fixture-denied")).await.unwrap_err();
        assert!(!err.to_string().contains("server-controlled diagnostic"));
        assert!(Arc::ptr_eq(&api.client(), &regular));
        let accepted = comparison(r#"{"token":{"access_token":"fixture-good"},"auth":{"id":999,"username":"Unverified"}}"#);
        let user = activate_verified_comparison(&api, accepted.clone()).await.unwrap();
        assert_eq!((user.id, user.username.as_str()), (42, "Verified account"));
        assert_eq!(api.clone().me().await.unwrap().id, 42);

        for credential in ["fixture-bad-profile", "fixture-move"] {
            assert!(activate_verified_comparison(&api, comparison(credential)).await.is_err());
            assert!(Arc::ptr_eq(&api.client(), &accepted));
        }
        assert_eq!(followed.load(Ordering::SeqCst), 0);
        assert!(!auth_path.exists());
        assert!(regular_store.get().is_none());
        api.set_comparison(None);
        assert!(Arc::ptr_eq(&api.client(), &regular));
        server.abort();
    }
}
