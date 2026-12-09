//! Read-only catalog and title orchestration for the GPUI client.

use std::{path::PathBuf, sync::Arc};

use crate::api::{
    AnimeApi,
    models::{AnimeDetails, AnimeSummary, CatalogFilter, Episode, Page},
};
use crate::auth::TokenStore;
use crate::error::AppResult;
use crate::net::{ApiClient, ApiConfig};

/// Independently paginated public listing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Feed {
    Latest,
    Catalog,
}

/// Public metadata associated with a title. No playback or account operation is implicit.
#[derive(Debug)]
pub struct Title {
    pub detail: AnimeDetails,
    pub episodes: Result<Vec<Episode>, crate::error::AppError>,
}

/// Construct an anonymous adapter. Never read or modify the incumbent application's credentials.
pub fn anonymous(config: ApiConfig) -> AppResult<AnimeApi> {
    anonymous_with_cache(config, None)
}

/// Construct an anonymous adapter with an optional directory for public API responses.
pub fn anonymous_with_cache(config: ApiConfig, cache: Option<PathBuf>) -> AppResult<AnimeApi> {
    Ok(AnimeApi::new(Arc::new(ApiClient::new_with_cache_dir(
        config,
        Arc::new(TokenStore::memory(None)),
        cache,
    )?)))
}

/// Fetch one page using the shared cache and limits. Search always uses the catalog endpoint.
pub async fn load(
    api: &AnimeApi,
    feed: Feed,
    page: u32,
    search: &str,
) -> AppResult<Page<AnimeSummary>> {
    let search = search.trim();
    let page = page.max(1);
    if feed == Feed::Latest && search.is_empty() {
        api.latest(page).await
    } else {
        api.catalog(&CatalogFilter {
            page: Some(page),
            q: (!search.is_empty()).then(|| search.to_owned()),
            ..CatalogFilter::default()
        })
        .await
    }
}

/// Fetch the title and related episode metadata together; episode failure does not hide its description.
pub async fn title(api: &AnimeApi, summary: &AnimeSummary) -> AppResult<Title> {
    let slug = if summary.slug_url.trim().is_empty() {
        summary.id.to_string()
    } else {
        summary.slug_url.clone()
    };
    let (detail, episodes) = tokio::join!(api.title(&slug), api.episodes(summary.id));
    Ok(Title {
        detail: detail?,
        episodes,
    })
}

/// Prefer the localized title, then a useful fallback for partially populated records.
pub fn localized(summary: &AnimeSummary) -> &str {
    summary
        .rus_name
        .as_deref()
        .filter(|x| !x.trim().is_empty())
        .or_else(|| summary.eng_name.as_deref().filter(|x| !x.trim().is_empty()))
        .or_else(|| (!summary.name.trim().is_empty()).then_some(summary.name.as_str()))
        .unwrap_or("Без названия")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn anonymous_navigation_uses_real_api_and_shared_cache() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        use axum::{
            Json, Router,
            extract::{RawQuery, State},
            http::{HeaderMap, StatusCode},
            routing::get,
        };
        use serde_json::json;

        let calls = Arc::new(AtomicUsize::new(0));
        let router = Router::new()
            .route(
                "/anime",
                get(
                    |State(calls): State<Arc<AtomicUsize>>, RawQuery(query): RawQuery, headers: HeaderMap| async move {
                        assert!(!headers.contains_key("authorization"));
                        assert!(query.as_deref().unwrap_or_default().contains("page=2"));
                        assert!(query.as_deref().unwrap_or_default().contains("fixture"));
                        calls.fetch_add(1, Ordering::Relaxed);
                        Json(json!({"data": [{"id": 42, "name": "Family", "rus_name": "Семья", "slug_url": "42--family"}]}))
                    },
                ),
            )
            .route(
                "/latest-updates",
                get(|| async { Json(json!({"data": [{"id": 43, "name": "Latest"}]})) }),
            )
            .route(
                "/anime/42--family",
                get(|| async { Json(json!({"data": {"id": 42, "name": "Family", "rus_name": "Семья"}})) }),
            )
            .route("/episodes", get(|| async { StatusCode::SERVICE_UNAVAILABLE }))
            .with_state(calls.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

        let api = anonymous(ApiConfig {
            base_url: format!("http://{address}"),
            retries: 0,
            ..ApiConfig::default()
        })
        .unwrap();
        let first = load(&api, Feed::Latest, 2, " fixture ").await.unwrap();
        let second = load(&api, Feed::Catalog, 2, "fixture").await.unwrap();
        assert_eq!(first.items[0].id, 42);
        assert_eq!(second.items[0].id, 42);
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert_eq!(
            load(&api, Feed::Latest, 1, "").await.unwrap().items[0].id,
            43
        );
        let detail = title(&api, &first.items[0]).await.unwrap();
        assert_eq!(localized(&detail.detail.base), "Семья");
        assert!(detail.episodes.is_err());
        server.abort();
    }

    #[test]
    fn localized_titles_never_present_blank_catalog_rows() {
        let mut title = AnimeSummary {
            rus_name: Some(" ".into()),
            eng_name: Some("English".into()),
            ..Default::default()
        };
        assert_eq!(localized(&title), "English");
        title.rus_name = Some("Северное сияние".into());
        assert_eq!(localized(&title), "Северное сияние");
        assert_eq!(localized(&AnimeSummary::default()), "Без названия");
    }
}
