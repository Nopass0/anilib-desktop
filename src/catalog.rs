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

/// Sort keys and Russian labels used by the current desktop catalog.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum CatalogSort {
    #[default]
    Popularity,
    Rating,
    Views,
    Updated,
    Release,
    Added,
    Name,
}

impl CatalogSort {
    /// Display order matches desktop's `SORT_OPTIONS`.
    pub const ALL: [Self; 7] = [
        Self::Popularity, Self::Rating, Self::Views, Self::Updated,
        Self::Release, Self::Added, Self::Name,
    ];

    pub fn wire(self) -> &'static str {
        match self {
            Self::Popularity => "rating_score",
            Self::Rating => "rate_avg",
            Self::Views => "views",
            Self::Updated => "last_episode_at",
            Self::Release => "releaseDate",
            Self::Added => "created_at",
            Self::Name => "rus_name",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Popularity => "Популярность",
            Self::Rating => "Рейтинг",
            Self::Views => "Просмотры",
            Self::Updated => "Обновление",
            Self::Release => "Дата выхода",
            Self::Added => "Дата добавления",
            Self::Name => "Название",
        }
    }
}

/// One genre can be neutral, required, or excluded, but never both.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GenreState { Neutral, Include, Exclude }

/// Reusable filter selection, independent of the query text and pagination cursor.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CatalogOptions {
    pub sort: Option<CatalogSort>,
    pub ascending: Option<bool>,
    pub types: Vec<i64>,
    pub status: Vec<i64>,
    pub genres: Vec<i64>,
    pub genres_exclude: Vec<i64>,
    pub year_min: Option<i32>,
    pub year_max: Option<i32>,
    /// Score in half-points: 15 represents 7.5/10.
    pub rating_half_points: Option<u8>,
}

impl CatalogOptions {
    fn toggle(values: &mut Vec<i64>, id: i64) {
        if id <= 0 { return; }
        match values.binary_search(&id) {
            Ok(i) => { values.remove(i); }
            Err(i) => values.insert(i, id),
        }
    }

    pub fn toggle_format(&mut self, id: i64) { Self::toggle(&mut self.types, id); }
    pub fn toggle_status(&mut self, id: i64) { Self::toggle(&mut self.status, id); }

    pub fn genre_state(&self, id: i64) -> GenreState {
        if self.genres.contains(&id) { GenreState::Include }
        else if self.genres_exclude.contains(&id) { GenreState::Exclude }
        else { GenreState::Neutral }
    }

    pub fn cycle_genre(&mut self, id: i64) {
        match self.genre_state(id) {
            GenreState::Neutral => Self::toggle(&mut self.genres, id),
            GenreState::Include => {
                Self::toggle(&mut self.genres, id);
                Self::toggle(&mut self.genres_exclude, id);
            }
            GenreState::Exclude => Self::toggle(&mut self.genres_exclude, id),
        }
    }

    /// Reset filters while retaining the selected sort, as the native page offers explicitly.
    pub fn without_filters(&self) -> Self {
        Self { sort: self.sort, ascending: self.ascending, ..Self::default() }
    }

    pub fn filter_count(&self) -> usize {
        self.types.len() + self.status.len() + self.genres.len() + self.genres_exclude.len()
            + usize::from(self.year_min.is_some() || self.year_max.is_some())
            + usize::from(self.rating_half_points.is_some())
    }
}

/// One native catalog navigation entry: full query, filters and the server ordering seed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CatalogRequest {
    pub query: String,
    pub page: u32,
    pub options: CatalogOptions,
    pub seed: Option<String>,
}

impl Default for CatalogRequest {
    fn default() -> Self {
        Self { query: String::new(), page: 1, options: CatalogOptions::default(), seed: None }
    }
}

impl CatalogRequest {
    /// Create a new ordering series for a changed filter.
    pub fn with_options(self, options: CatalogOptions) -> Self {
        if self.options == options { return self; }
        Self { options, page: 1, seed: None, ..self }
    }

    /// Search retains the user's filters and sorting, but starts a new ordering series.
    pub fn with_query(self, query: &str) -> Self {
        let query = query.trim();
        if self.query == query { return self; }
        Self { query: query.to_owned(), page: 1, seed: None, ..self }
    }

    /// Convert the route into the already shared Rust/Tauri wire model.
    pub fn api_filter(&self) -> CatalogFilter {
        let q = self.query.trim();
        CatalogFilter {
            q: (!q.is_empty()).then(|| q.to_owned()),
            page: Some(self.page.max(1)),
            sort_by: self.options.sort.map(|key| key.wire().to_owned()),
            sort_type: self.options.ascending.map(|asc| if asc { "asc" } else { "desc" }.to_owned()),
            types: self.options.types.clone(),
            status: self.options.status.clone(),
            genres: self.options.genres.clone(),
            genres_exclude: self.options.genres_exclude.clone(),
            year_min: self.options.year_min,
            year_max: self.options.year_max,
            rating_min: self.options.rating_half_points.filter(|r| (1..=20).contains(r)).map(|r| f64::from(r)/2.0),
            seed: self.seed.clone(),
            ..CatalogFilter::default()
        }
    }
}

/// Query the real catalog using the same API transport, encoding and cache as Tauri.
pub async fn load_catalog(api: &AnimeApi, request: &CatalogRequest) -> AppResult<Page<AnimeSummary>> {
    api.catalog(&request.api_filter()).await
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
    if summary.id > 0 {
        let (detail, episodes) = tokio::join!(api.title(&slug), api.episodes(summary.id));
        return Ok(Title { detail: detail?, episodes });
    }
    let detail = api.title(&slug).await?;
    let episodes = api.episodes(detail.base.id).await;
    Ok(Title {
        detail,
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

    #[test]
    fn filter_changes_restart_page_and_genres_cycle_exclusively() {
        let initial = CatalogRequest {
            query: "исекай".into(),
            page: 4,
            seed: Some("retained-order".into()),
            ..CatalogRequest::default()
        };
        assert_eq!(initial.clone().with_options(CatalogOptions::default()), initial);
        let mut options = initial.options.clone();
        options.toggle_format(9);
        options.toggle_format(2);
        assert_eq!(options.types, vec![2, 9]);
        assert_eq!(options.genre_state(7), GenreState::Neutral);
        options.cycle_genre(7);
        assert_eq!(options.genre_state(7), GenreState::Include);
        options.cycle_genre(7);
        assert_eq!(options.genre_state(7), GenreState::Exclude);
        assert!(options.genres.is_empty());
        options.cycle_genre(7);
        assert_eq!(options.genre_state(7), GenreState::Neutral);
        options.sort = Some(CatalogSort::Rating);
        options.ascending = Some(true);
        let next = initial.with_options(options);
        assert_eq!(next.page, 1);
        assert!(next.seed.is_none());
        assert_eq!(next.query, "исекай");
        let searched = next.clone().with_query(" фантастика ");
        assert_eq!(searched.query, "фантастика");
        assert_eq!(searched.options.sort, Some(CatalogSort::Rating));
        assert_eq!(searched.options.without_filters().ascending, Some(true));
        assert!(searched.options.without_filters().types.is_empty());
    }

    #[tokio::test]
    async fn native_filters_match_shared_query_contract_and_keep_server_seed() {
        use axum::{Json, Router, extract::RawQuery, http::HeaderMap, routing::get};
        use serde_json::json;
        let router = Router::new()
            .route("/constants", get(|RawQuery(query): RawQuery| async move {
                let query = query.unwrap();
                assert!(query.contains("types") && query.contains("status") && query.contains("genres"));
                Json(json!({"data": {
                    "types": [{"id": 2, "label": "TV", "site_ids": [5]}, {"id": 90, "label": "Other site", "site_ids": [1]}],
                    "genres": [{"id": 7, "label": "Приключения"}, {"id": 8, "label": "Драма"}],
                    "status": [{"id": 3, "label": "Завершён"}]
                }}))
            }))
            .route("/anime", get(|RawQuery(query): RawQuery, headers: HeaderMap| async move {
                assert!(!headers.contains_key("authorization"));
                let raw = query.unwrap();
                let pairs: Vec<_> = url::form_urlencoded::parse(raw.as_bytes()).collect();
                let value = |key: &str| {
                    pairs.iter().find(|(name, _)| name == key).map(|(_, val)| val.as_ref())
                };
                for (key, expected) in [
                    ("q", "космос"), ("types[]", "2"), ("status[]", "3"), ("genres[]", "7"),
                    ("genres_exclude[]", "8"), ("year_min", "2010"), ("year_max", "2019"),
                    ("rating_min", "7.5"), ("sort_by", "releaseDate"), ("sort_type", "asc"),
                ] { assert_eq!(value(key), Some(expected), "query option {key}"); }
                let page = value("page").unwrap().parse::<u32>().unwrap();
                assert_eq!(value("seed"), if page == 1 { None } else { Some("ordered+fixture") });
                Json(json!({"data": [{"id": page, "name": "Fixture"}],
                    "meta": {"current_page": page, "has_next_page": page == 1, "seed": "ordered+fixture"}}))
            }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap(); });

        let api = anonymous(ApiConfig { base_url: format!("http://{addr}"), retries: 0, ..Default::default() }).unwrap();
        let constants = api.constants().await.unwrap();
        assert_eq!(constants.types.len(), 1, "reject non-anime sites in the shared dictionary");
        let mut options = CatalogOptions {
            sort: Some(CatalogSort::Release), ascending: Some(true),
            year_min: Some(2010), year_max: Some(2019), rating_half_points: Some(15),
            ..Default::default()
        };
        options.toggle_format(constants.types[0].id);
        options.toggle_status(constants.status[0].id);
        options.cycle_genre(constants.genres[0].id);
        options.cycle_genre(constants.genres[1].id);
        options.cycle_genre(constants.genres[1].id);
        let mut request = CatalogRequest::default().with_query("космос").with_options(options);
        let first = load_catalog(&api, &request).await.unwrap();
        assert_eq!(first.page, 1);
        assert!(first.has_next);
        request.seed = first.seed;
        request.page = 2;
        let next = load_catalog(&api, &request).await.unwrap();
        assert_eq!(next.items[0].id, 2);
        assert_eq!(next.seed.as_deref(), Some("ordered+fixture"));
        assert!(!next.has_next);
        // Replaying a saved page uses exactly the same filter / ordering snapshot.
        assert_eq!(load_catalog(&api, &request).await.unwrap().items[0].id, 2);
        server.abort();
    }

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
