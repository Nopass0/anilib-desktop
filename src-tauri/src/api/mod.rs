//! High-level, typed AniLib API built on [`ApiClient`].

pub mod de;
pub mod models;

use std::sync::Arc;
use std::time::Duration;

use reqwest::Method;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

use crate::error::{AppError, AppResult};
use crate::net::{ApiClient, CachePolicy, Envelope, Query};
use models::*;

/// Numeric id of the anime site.
pub const ANIME_SITE_ID: i64 = 5;

/// Cache lifetimes per endpoint family.
mod ttl {
    use std::time::Duration;
    /// Dictionaries rarely change.
    pub const CONSTANTS: Duration = Duration::from_secs(24 * 3600);
    /// Title pages.
    pub const TITLE: Duration = Duration::from_secs(15 * 60);
    /// Catalog pages.
    pub const CATALOG: Duration = Duration::from_secs(5 * 60);
    /// Episode lists / episodes.
    pub const EPISODES: Duration = Duration::from_secs(5 * 60);
    /// New releases feed.
    pub const FEED: Duration = Duration::from_secs(180);
    /// User data (invalidated automatically on mutations).
    pub const USER: Duration = Duration::from_secs(120);
}

/// Extracts numeric title id from a slug such as `"20152--frieren"` or `"20152"`.
pub(crate) fn parse_slug_id(slug_url: &str) -> Option<i64> {
    let head = slug_url.split("--").next()?.trim();
    head.parse::<i64>().ok().filter(|&id| id > 0)
}

/// Typed facade over the API.
#[derive(Debug, Clone)]
pub struct AnimeApi {
    client: Arc<ApiClient>,
    comparison: Arc<parking_lot::RwLock<Option<Arc<ApiClient>>>>,
}

impl AnimeApi {
    /// Wraps a client.
    ///
    /// # Arguments
    /// * `client` – shared HTTP client.
    pub fn new(client: Arc<ApiClient>) -> Self {
        Self { client, comparison: Arc::default() }
    }

    /// Take a snapshot of the active client; in-flight requests retain their original client.
    pub fn client(&self) -> Arc<ApiClient> {
        self.comparison.read().clone().unwrap_or_else(|| self.client.clone())
    }

    /// The regular OAuth client and its on-disk cache.
    pub(crate) fn persistent_client(&self) -> &Arc<ApiClient> {
        &self.client
    }

    /// Install a verified comparison client, or drop it to resume the regular client.
    pub(crate) fn set_comparison(&self, client: Option<Arc<ApiClient>>) {
        *self.comparison.write() = client;
    }

    /// GET helper returning only `data`.
    async fn data<T: DeserializeOwned + Send + 'static>(&self, path: &str, q: Query, ttl: Duration) -> AppResult<T> {
        Ok(self.client().get::<T>(path, &q, CachePolicy::Ttl(ttl)).await?.data)
    }

    /// Searches the catalog (60 items per page).
    ///
    /// # Arguments
    /// * `f` – filter from the UI.
    ///
    /// # Returns
    /// One page of titles with average rating included.
    pub async fn catalog(&self, f: &CatalogFilter) -> AppResult<Page<AnimeSummary>> {
        let page = f.page.unwrap_or(1).max(1);
        let env = self.client().get::<Vec<AnimeSummary>>("/anime", &catalog_query(f), CachePolicy::Ttl(ttl::CATALOG)).await?;
        Ok(to_page(env, page))
    }

    /// New-episodes feed (`/latest-updates`), each item carries `metadata.latest_items`.
    ///
    /// # Arguments
    /// * `page` – 1-based page.
    pub async fn latest(&self, page: u32) -> AppResult<Page<AnimeSummary>> {
        let page = page.max(1);
        let env = self
            .client()
            .get::<Vec<AnimeSummary>>("/latest-updates", &Query::new().push("page", page), CachePolicy::Ttl(ttl::FEED))
            .await?;
        Ok(to_page(env, page))
    }

    /// Full title page.
    ///
    /// # Arguments
    /// * `slug_url` – `<id>--<slug>` or numeric id.
    ///
    /// # Returns
    /// Details with plain-text `description` and the user's bookmark (when logged in).
    pub async fn title(&self, slug_url: &str) -> AppResult<AnimeDetails> {
        let fields = [
            "background", "eng_name", "otherNames", "summary", "releaseDate", "type_id", "caution", "views", "close_view",
            "rate_avg", "rate", "genres", "tags", "teams", "user", "franchise", "authors", "publisher", "userRating",
            "moderated", "metadata", "metadata.count", "metadata.close_comments", "anime_status_id", "time",
            "episodes", "episodes_count", "episodesSchedule", "shiki_rate",
        ];
        let q = Query::new().push_all("fields", &fields);
        let path = format!("/anime/{}", encode_segment(slug_url));
        let logged_in = self.client().tokens().get().is_some();
        let slug_id = if logged_in { parse_slug_id(slug_url) } else { None };

        // `fields[]=userBookmark` is rejected for single titles (422), so fetch it in parallel when slug has numeric ID.
        let (details_res, bm_res) = if let Some(id) = slug_id {
            let (dr, br) = tokio::join!(
                self.data::<AnimeDetails>(&path, q, ttl::TITLE),
                self.title_bookmark(id),
            );
            (dr, Some(br))
        } else {
            (self.data::<AnimeDetails>(&path, q, ttl::TITLE).await, None)
        };

        let mut d: AnimeDetails = details_res?;
        d.description = d.summary_doc.as_ref().map(doc_to_text).unwrap_or_default();
        if let Some(br) = bm_res {
            d.user_bookmark = br.ok().flatten();
        } else if logged_in {
            d.user_bookmark = self.title_bookmark(d.base.id).await.ok().flatten();
        }
        Ok(d)
    }

    /// Pre-warms TLS/HTTP2 pool and core startup endpoints in parallel without blocking app launch.
    pub async fn warmup(&self) {
        let authed = self.client().tokens().get().is_some();
        if authed {
            let _ = tokio::join!(self.latest(1), self.constants(), self.me(), self.folders());
        } else {
            let _ = tokio::join!(self.latest(1), self.constants());
        }
    }

    /// The logged-in user's bookmark of one title (`GET /anime/{id}/bookmark`).
    ///
    /// # Arguments
    /// * `anime_id` – title id.
    ///
    /// # Returns
    /// `None` when the title is not in any list.
    pub async fn title_bookmark(&self, anime_id: i64) -> AppResult<Option<UserBookmarkRef>> {
        let env = self.client().get::<Option<UserBookmarkRef>>(&format!("/anime/{anime_id}/bookmark"), &Query::new(), CachePolicy::Ttl(ttl::USER)).await;
        match env {
            Ok(e) => Ok(e.data.filter(|b| b.id > 0)),
            Err(AppError::Http { status: 404, .. }) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Related titles (sequels, prequels …).
    ///
    /// # Arguments
    /// * `slug_url` – title slug.
    pub async fn relations(&self, slug_url: &str) -> AppResult<Vec<RelatedEntry>> {
        self.data(&format!("/anime/{}/relations", encode_segment(slug_url)), Query::new(), ttl::TITLE).await
    }

    /// Similar titles.
    ///
    /// # Arguments
    /// * `slug_url` – title slug.
    pub async fn similar(&self, slug_url: &str) -> AppResult<Vec<SimilarEntry>> {
        self.data(&format!("/anime/{}/similar", encode_segment(slug_url)), Query::new(), ttl::TITLE).await
    }

    /// All released episodes of a title (without players).
    ///
    /// # Arguments
    /// * `anime_id` – title id.
    pub async fn episodes(&self, anime_id: i64) -> AppResult<Vec<Episode>> {
        self.data("/episodes", Query::new().push("anime_id", anime_id), ttl::EPISODES).await
    }

    /// One episode with its players.
    ///
    /// # Arguments
    /// * `episode_id` – episode id.
    pub async fn episode(&self, episode_id: i64) -> AppResult<Episode> {
        self.data(&format!("/episodes/{episode_id}"), Query::new(), ttl::EPISODES).await
    }

    /// Comments of a title (post_type anime) or an episode (post_type episodes).
    ///
    /// # Arguments
    /// * `post_id` - title id or episode id.
    /// * `post_type` - "anime" or "episodes".
    /// * `page` - 1-based page (25 roots per page).
    /// * `sort` - "best" (by votes) or "new".
    pub async fn comments(&self, post_id: i64, post_type: &str, page: u32, sort: &str) -> AppResult<CommentsPage> {
        /// Wire shape of the comments payload.
        #[derive(serde::Deserialize)]
        struct Raw {
            #[serde(default, deserialize_with = "de::list")]
            root: Vec<Comment>,
            #[serde(default, deserialize_with = "de::list")]
            replies: Vec<Comment>,
        }
        let post_type = if post_type == "episodes" { "episodes" } else { "anime" };
        let page = page.max(1);
        let (sort_by, sort_type) = if sort == "best" { ("votes_up", "desc") } else { ("id", "desc") };
        let q = Query::new().push("post_id", post_id).push("post_type", post_type).push("page", page).push("sort_by", sort_by).push("sort_type", sort_type);
        let env = self.client().get::<Raw>("/comments", &q, CachePolicy::Ttl(Duration::from_secs(180))).await?;
        let has_next = env.meta.as_ref().and_then(|m| m.get("has_next_page")).and_then(Value::as_bool).unwrap_or(false);
        Ok(CommentsPage { root: env.data.root, replies: env.data.replies, page, has_next })
    }

    /// Dictionaries filtered to the anime site.
    pub async fn constants(&self) -> AppResult<Constants> {
        let q = Query::new().push_all("fields", &["genres", "tags", "types", "status", "ageRestriction", "videoServers"]);
        let mut c: Constants = self.data("/constants", q, ttl::CONSTANTS).await?;
        let keep = |v: &mut Vec<DictEntry>| v.retain(|e| e.site_ids.is_empty() || e.site_ids.contains(&ANIME_SITE_ID));
        keep(&mut c.genres);
        keep(&mut c.tags);
        keep(&mut c.types);
        keep(&mut c.status);
        keep(&mut c.age_restriction);
        Ok(c)
    }

    /// The logged-in user.
    ///
    /// # Errors
    /// [`AppError::Auth`] when not logged in.
    pub async fn me(&self) -> AppResult<User> {
        if self.client().tokens().get().is_none() {
            return Err(AppError::Auth("не выполнен вход".into()));
        }
        self.data("/auth/me", Query::new(), ttl::USER).await
    }

    /// Bookmark folders of the logged-in user (anime only, sorted).
    pub async fn folders(&self) -> AppResult<Vec<BookmarkFolder>> {
        let me = self.me().await?;
        let mut all: Vec<BookmarkFolder> = self.data(&format!("/bookmarks/folder/{}", me.id), Query::new(), ttl::USER).await?;
        all.retain(|f| f.site_ids.is_empty() || f.site_ids.contains(&ANIME_SITE_ID));
        all.sort_by_key(|f| f.order);
        Ok(all)
    }

    /// One page of a bookmark folder.
    ///
    /// # Arguments
    /// * `folder_id` – folder id.
    /// * `page` – 1-based page.
    /// * `sort_by` – `updated_at`, `name`, `rate_avg` …
    /// * `q` – optional name filter.
    pub async fn bookmarks(&self, folder_id: i64, page: u32, sort_by: Option<String>, q: Option<String>) -> AppResult<Page<Bookmark>> {
        let me = self.me().await?;
        let page = page.max(1);
        let query = Query::new()
            .push("user_id", me.id)
            .push("status", folder_id)
            .push("page", page)
            .push_opt("sort_by", sort_by)
            .push("sort_type", "desc")
            .push_opt("q", q.filter(|s| !s.trim().is_empty()));
        let env = self.client().get::<Vec<Bookmark>>("/bookmarks", &query, CachePolicy::Ttl(ttl::USER)).await?;
        Ok(to_page(env, page))
    }

    /// Puts a title into a folder (creates or moves the bookmark).
    ///
    /// # Arguments
    /// * `slug_url` – title slug (`<id>--<name>`, the API identifies the title by it).
    /// * `folder_id` – target folder.
    ///
    /// The API expects `{ media_type, media_slug, bookmark: { status } }`; the same request creates
    /// a bookmark or moves the existing one.
    pub async fn set_bookmark(&self, slug_url: &str, folder_id: i64) -> AppResult<()> {
        self.client().mutate(Method::POST, "/bookmarks", &Query::new(), Some(bookmark_body(slug_url, folder_id))).await?;
        self.invalidate_user_data();
        Ok(())
    }

    /// Removes a bookmark.
    ///
    /// # Arguments
    /// * `bookmark_id` – bookmark id (`UserBookmarkRef::id` / `Bookmark::id`).
    pub async fn remove_bookmark(&self, bookmark_id: i64) -> AppResult<()> {
        self.client()
            .mutate(Method::DELETE, &format!("/bookmarks/{bookmark_id}"), &Query::new().push("media_type", "anime"), None)
            .await?;
        self.invalidate_user_data();
        Ok(())
    }

    /// Drops cached responses that depend on the user's lists.
    fn invalidate_user_data(&self) {
        self.client().cache().invalidate_matching("/bookmarks");
        self.client().cache().invalidate_matching("/anime/");
    }
}

/// Percent-encodes one path segment.
fn encode_segment(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

/// Maps a [`CatalogFilter`] to the server's query parameters.
///
/// # Arguments
/// * `f` – UI filter.
///
/// # Returns
/// Laravel-style query (always includes the average rating fields).
pub fn catalog_query(f: &CatalogFilter) -> Query {
    Query::new()
        .push_opt("q", f.q.as_deref().map(str::trim).filter(|s| !s.is_empty()))
        .push("page", f.page.unwrap_or(1).max(1))
        .push_opt("sort_by", f.sort_by.as_deref())
        .push_opt("sort_type", f.sort_type.as_deref())
        .push_all("types", &f.types)
        .push_all("status", &f.status)
        .push_all("genres", &f.genres)
        .push_all("genres_exclude", &f.genres_exclude)
        .push_all("tags", &f.tags)
        .push_all("tags_exclude", &f.tags_exclude)
        .push_all("caution", &f.age_restriction)
        .push_opt("year_min", f.year_min)
        .push_opt("year_max", f.year_max)
        .push_opt("rating_min", f.rating_min)
        .push_opt("rate_min", f.votes_min)
        .push_all("bookmarks", &f.bookmarks)
        .push_all("bookmarks_exclude", &f.bookmarks_exclude)
        .push_opt("seed", f.seed.as_deref())
        .push_all("fields", &["rate", "rate_avg", "userBookmark"])
}

/// Normalises an envelope into a [`Page`].
///
/// # Arguments
/// * `env` – raw envelope.
/// * `requested` – the page that was asked for (fallback when meta lacks it).
pub fn to_page<T>(env: Envelope<Vec<T>>, requested: u32) -> Page<T> {
    let meta = env.meta.unwrap_or(Value::Null);
    let page = meta
        .get("current_page")
        .or_else(|| meta.get("page"))
        .and_then(Value::as_u64)
        .map(|p| p as u32)
        .unwrap_or(requested);
    let has_next = meta
        .get("has_next_page")
        .and_then(Value::as_bool)
        .or_else(|| env.links.as_ref().and_then(|l| l.get("next")).map(|n| n.is_string()))
        // `latest-updates` has neither: assume more while the page is full.
        .unwrap_or_else(|| {
            let per = meta.get("per_page").and_then(Value::as_u64).unwrap_or(0) as usize;
            per > 0 && env.data.len() >= per
        });
    let seed = meta.get("seed").and_then(Value::as_str).map(str::to_owned);
    Page { items: env.data, page, has_next, seed }
}

/// Builds the absolute URL of an own-CDN video file.
///
/// # Arguments
/// * `servers` – video servers from [`Constants`].
/// * `domain` – `Player::video_domain` (falls back to the first server).
/// * `href` – `VideoQuality::href` (path relative to the server root).
///
/// # Returns
/// Absolute, percent-encoded URL.
///
/// # Errors
/// [`AppError::Other`] when no server is known or the URL is invalid.
pub fn resolve_video_url(servers: &[VideoServer], domain: Option<&str>, href: &str) -> AppResult<String> {
    if href.starts_with("http://") || href.starts_with("https://") {
        return Ok(href.to_owned());
    }
    let server = domain
        .and_then(|d| servers.iter().find(|s| s.id == d))
        .or_else(|| servers.first())
        .ok_or_else(|| AppError::Other("неизвестен видеосервер".into()))?;
    let mut root = server.url.clone();
    if !root.ends_with('/') {
        root.push('/');
    }
    let base = url::Url::parse(&root).map_err(|e| AppError::Other(e.to_string()))?;
    base.join(href.trim_start_matches('/')).map(String::from).map_err(|e| AppError::Other(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_query_maps_names() {
        let f = CatalogFilter {
            q: Some("  ".into()),
            genres: vec![1, 2],
            age_restriction: vec![3],
            votes_min: Some(50),
            sort_by: Some("rate_avg".into()),
            ..Default::default()
        };
        let s = catalog_query(&f).encode();
        assert!(!s.contains("q="), "blank search is skipped");
        assert!(s.contains("genres%5B%5D=1&genres%5B%5D=2"));
        assert!(s.contains("caution%5B%5D=3"));
        assert!(s.contains("rate_min=50"));
        assert!(s.contains("page=1"));
        assert!(s.contains("sort_by=rate_avg"));
    }

    #[test]
    fn page_normalisation_variants() {
        let env = Envelope { data: vec![1, 2], meta: Some(json!({"current_page": 3, "has_next_page": true, "seed": "abc"})), links: None };
        let p = to_page(env, 1);
        assert_eq!((p.page, p.has_next, p.seed.as_deref()), (3, true, Some("abc")));
        let env = Envelope { data: vec![1; 15], meta: Some(json!({"current_page": 1, "per_page": 15})), links: None };
        assert!(to_page(env, 1).has_next, "full page without flags → assume next");
        let env = Envelope { data: vec![1], meta: None, links: Some(json!({"next": null})) };
        assert!(!to_page(env, 2).has_next);
    }

    #[test]
    fn resolves_video_urls_with_non_ascii_root() {
        let servers = vec![
            VideoServer { id: "main".into(), label: "".into(), url: "https://video1.cdnlibs.org/.аs/".into() },
            VideoServer { id: "secondary_1".into(), label: "".into(), url: "https://video2.cdnlibs.org".into() },
        ];
        let u = resolve_video_url(&servers, Some("main"), "/uploads/a_720.mp4").expect("url");
        assert_eq!(u, "https://video1.cdnlibs.org/.%D0%B0s/uploads/a_720.mp4");
        let u = resolve_video_url(&servers, Some("secondary_1"), "/uploads/b.mp4").expect("url");
        assert_eq!(u, "https://video2.cdnlibs.org/uploads/b.mp4");
        assert!(resolve_video_url(&[], None, "/x").is_err());
        assert_eq!(resolve_video_url(&[], None, "https://a/b").expect("abs"), "https://a/b");
    }

    #[test]
    fn parse_slug_id_handles_numeric_and_slug_forms() {
        assert_eq!(parse_slug_id("20152--frieren-beyond-journeys-end"), Some(20152));
        assert_eq!(parse_slug_id("12345"), Some(12345));
        assert_eq!(parse_slug_id("0--zero"), None);
        assert_eq!(parse_slug_id("frieren"), None);
    }
}

/// Request body that puts a title into a bookmark folder.
///
/// # Arguments
/// * `slug_url` – title slug.
/// * `folder_id` – folder (status) id.
pub fn bookmark_body(slug_url: &str, folder_id: i64) -> serde_json::Value {
    json!({ "media_type": "anime", "media_slug": slug_url, "bookmark": { "status": folder_id } })
}

#[cfg(test)]
mod bookmark_tests {
    #[test]
    fn bookmark_body_matches_the_site() {
        assert_eq!(
            super::bookmark_body("26847--x", 22),
            serde_json::json!({ "media_type": "anime", "media_slug": "26847--x", "bookmark": { "status": 22 } })
        );
    }
}
