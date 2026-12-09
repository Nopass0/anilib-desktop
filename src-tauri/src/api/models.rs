//! Typed models of the API responses (subset used by the app).
//!
//! Field names mirror the wire format so the same JSON shape reaches the frontend; the TypeScript
//! mirror lives in `src/lib/types.ts`. App-specific structs (`Page`, `CatalogFilter`, …) use camelCase.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::de;

/// Image set of covers / avatars.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Cover {
    /// Small preview URL.
    #[serde(default, deserialize_with = "de::string")]
    pub thumbnail: String,
    /// Full-size URL.
    #[serde(default, rename = "default", deserialize_with = "de::string")]
    pub default_url: String,
    /// Medium URL.
    #[serde(default, deserialize_with = "de::string")]
    pub md: String,
}

/// `{ id, label }` dictionary entry.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct LabeledId {
    /// Numeric id.
    #[serde(default, deserialize_with = "de::int")]
    pub id: i64,
    /// Display label.
    #[serde(default, deserialize_with = "de::string")]
    pub label: String,
}

/// Aggregated rating.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Rating {
    /// Average 0–10 as string (`"9.35"`).
    #[serde(default, deserialize_with = "de::string")]
    pub average: String,
    /// Rounded average for display.
    #[serde(default, rename = "averageFormated", deserialize_with = "de::string")]
    pub average_formated: String,
    /// Number of votes.
    #[serde(default, deserialize_with = "de::int")]
    pub votes: i64,
    /// Votes for display (`"9.8 K"`).
    #[serde(default, rename = "votesFormated", deserialize_with = "de::string")]
    pub votes_formated: String,
    /// The current user's score (0 when not rated).
    #[serde(default, deserialize_with = "de::float")]
    pub user: f64,
}

/// Episode status (`{ id: "default", label: "Полноценный эпизод" }`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct EpisodeStatus {
    /// Status code string.
    #[serde(default, deserialize_with = "de::string")]
    pub id: String,
    /// Display label.
    #[serde(default, deserialize_with = "de::string")]
    pub label: String,
}

/// Dubbing / subtitle team reference.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct TeamRef {
    /// Team id.
    #[serde(default, deserialize_with = "de::int")]
    pub id: i64,
    /// Team name.
    #[serde(default, deserialize_with = "de::string")]
    pub name: String,
    /// Logo.
    #[serde(default, deserialize_with = "de::lenient")]
    pub cover: Option<Cover>,
}

/// One quality variant of an own-CDN video.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct VideoQuality {
    /// Path relative to the video server root.
    #[serde(default, deserialize_with = "de::string")]
    pub href: String,
    /// Vertical resolution (1080, 720, …).
    #[serde(default, deserialize_with = "de::int")]
    pub quality: i64,
    /// Approximate bitrate in kbit/s.
    #[serde(default, deserialize_with = "de::int")]
    pub bitrate: i64,
}

/// Own-CDN video description.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct VideoInfo {
    /// Video id.
    #[serde(default, deserialize_with = "de::int")]
    pub id: i64,
    /// Available qualities.
    #[serde(default, deserialize_with = "de::list")]
    pub quality: Vec<VideoQuality>,
}

/// External subtitle file of a player.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Subtitle {
    /// Id.
    #[serde(default, deserialize_with = "de::int")]
    pub id: i64,
    /// `vtt` or `ass`.
    #[serde(default, deserialize_with = "de::string")]
    pub format: String,
    /// Absolute URL.
    #[serde(default, deserialize_with = "de::string")]
    pub src: String,
}

/// A player (video source) of an episode.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Player {
    /// Player id.
    #[serde(default, deserialize_with = "de::int")]
    pub id: i64,
    /// Episode id.
    #[serde(default, deserialize_with = "de::int")]
    pub episode_id: i64,
    /// `Animelib` (own CDN, direct mp4) or `Kodik` (iframe embed).
    #[serde(default, deserialize_with = "de::string")]
    pub player: String,
    /// Voice-over / subtitles.
    #[serde(default, deserialize_with = "de::lenient")]
    pub translation_type: Option<LabeledId>,
    /// Team.
    #[serde(default, deserialize_with = "de::lenient")]
    pub team: Option<TeamRef>,
    /// Video server id (`main`, `secondary_1`, …).
    #[serde(default, deserialize_with = "de::opt_string")]
    pub video_domain: Option<String>,
    /// Embed URL for external players (protocol-relative).
    #[serde(default, deserialize_with = "de::opt_string")]
    pub src: Option<String>,
    /// Own-CDN video.
    #[serde(default, deserialize_with = "de::lenient")]
    pub video: Option<VideoInfo>,
    /// External subtitle files.
    #[serde(default, deserialize_with = "de::list")]
    pub subtitles: Vec<Subtitle>,
    /// Opening/ending markers (shape not documented, passed through).
    #[serde(default, deserialize_with = "de::list")]
    pub timecode: Vec<Value>,
    /// View count.
    #[serde(default, deserialize_with = "de::int")]
    pub views: i64,
}

/// Episode.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Episode {
    /// Episode id.
    #[serde(default, deserialize_with = "de::int")]
    pub id: i64,
    /// Optional episode name.
    #[serde(default, deserialize_with = "de::string")]
    pub name: String,
    /// Episode number (may be fractional, e.g. `"12.5"`).
    #[serde(default, deserialize_with = "de::string")]
    pub number: String,
    /// Season number.
    #[serde(default, deserialize_with = "de::string")]
    pub season: String,
    /// Title id.
    #[serde(default, deserialize_with = "de::int")]
    pub anime_id: i64,
    /// Release timestamp (ISO).
    #[serde(default, deserialize_with = "de::opt_string")]
    pub created_at: Option<String>,
    /// Sequential index across seasons.
    #[serde(default, deserialize_with = "de::lenient")]
    pub item_number: Option<i64>,
    /// Status.
    #[serde(default, deserialize_with = "de::lenient")]
    pub status: Option<EpisodeStatus>,
    /// Players (only in single-episode / latest-updates responses).
    #[serde(default, deserialize_with = "de::lenient")]
    pub players: Option<Vec<Player>>,
}

/// Recently released episodes attached to a title in the feed.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct LatestItems {
    /// Number of new episodes.
    #[serde(default, deserialize_with = "de::int")]
    pub count: i64,
    /// The episodes (with players).
    #[serde(default, deserialize_with = "de::list")]
    pub items: Vec<Episode>,
}

/// `metadata` block of list items.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SummaryMetadata {
    /// Present in the latest-updates feed.
    #[serde(default, deserialize_with = "de::lenient")]
    pub latest_items: Option<LatestItems>,
    /// Present in bookmark lists.
    #[serde(default, deserialize_with = "de::lenient")]
    pub last_item: Option<Episode>,
}

/// Title as returned by list endpoints.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AnimeSummary {
    /// Title id.
    #[serde(default, deserialize_with = "de::int")]
    pub id: i64,
    /// Original (romaji) name.
    #[serde(default, deserialize_with = "de::string")]
    pub name: String,
    /// Russian name.
    #[serde(default, deserialize_with = "de::opt_string")]
    pub rus_name: Option<String>,
    /// English name.
    #[serde(default, deserialize_with = "de::opt_string")]
    pub eng_name: Option<String>,
    /// `<id>--<slug>` used in URLs.
    #[serde(default, deserialize_with = "de::string")]
    pub slug_url: String,
    /// Content model (`anime`, sometimes `manga` in relations).
    #[serde(default, deserialize_with = "de::string")]
    pub model: String,
    /// Cover images.
    #[serde(default, deserialize_with = "de::lenient")]
    pub cover: Option<Cover>,
    /// Age rating.
    #[serde(default, rename = "ageRestriction", deserialize_with = "de::lenient")]
    pub age_restriction: Option<LabeledId>,
    /// Format (TV, Movie …).
    #[serde(default, rename = "type", deserialize_with = "de::lenient")]
    pub kind: Option<LabeledId>,
    /// Rating.
    #[serde(default, deserialize_with = "de::lenient")]
    pub rating: Option<Rating>,
    /// Ongoing / finished / announced.
    #[serde(default, deserialize_with = "de::lenient")]
    pub status: Option<LabeledId>,
    /// Release date for display.
    #[serde(default, rename = "releaseDateString", deserialize_with = "de::opt_string")]
    pub release_date_string: Option<String>,
    /// Shikimori score.
    #[serde(default, deserialize_with = "de::opt_float")]
    pub shiki_rate: Option<f64>,
    /// Time of the latest episode (feed only).
    #[serde(default, deserialize_with = "de::opt_string")]
    pub last_item_at: Option<String>,
    /// Feed / bookmark metadata.
    #[serde(default, deserialize_with = "de::lenient")]
    pub metadata: Option<SummaryMetadata>,
}

/// Genre / tag reference.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Taxon {
    /// Id.
    #[serde(default, deserialize_with = "de::int")]
    pub id: i64,
    /// Name.
    #[serde(default, deserialize_with = "de::string")]
    pub name: String,
}

/// Studio / author reference.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Participant {
    /// Id.
    #[serde(default, deserialize_with = "de::int")]
    pub id: i64,
    /// Name.
    #[serde(default, deserialize_with = "de::string")]
    pub name: String,
    /// Russian name.
    #[serde(default, deserialize_with = "de::opt_string")]
    pub rus_name: Option<String>,
}

/// Planned episode air time.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct EpisodeSchedule {
    /// Episode number.
    #[serde(default, deserialize_with = "de::string")]
    pub number: String,
    /// ISO time.
    #[serde(default, deserialize_with = "de::string")]
    pub airing_at: String,
}

/// Hero background.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Background {
    /// Image URL.
    #[serde(default, deserialize_with = "de::string")]
    pub url: String,
}

/// The user's bookmark of a title (from `fields[]=userBookmark`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct UserBookmarkRef {
    /// Bookmark id (needed to delete it).
    #[serde(default, deserialize_with = "de::int")]
    pub id: i64,
    /// Folder id.
    #[serde(default, deserialize_with = "de::int")]
    pub status: i64,
}

/// Full title page.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AnimeDetails {
    /// Common fields.
    #[serde(flatten)]
    pub base: AnimeSummary,
    /// Alternative names.
    #[serde(default, rename = "otherNames", deserialize_with = "de::list")]
    pub other_names: Vec<String>,
    /// Hero background.
    #[serde(default, deserialize_with = "de::lenient")]
    pub background: Option<Background>,
    /// Rich-text description (wire only; converted into `description`).
    #[serde(default, rename = "summary", skip_serializing)]
    pub summary_doc: Option<Value>,
    /// Plain-text description computed from `summary`.
    #[serde(default)]
    pub description: String,
    /// Genres.
    #[serde(default, deserialize_with = "de::list")]
    pub genres: Vec<Taxon>,
    /// Tags.
    #[serde(default, deserialize_with = "de::list")]
    pub tags: Vec<Taxon>,
    /// Studios.
    #[serde(default, deserialize_with = "de::list")]
    pub publisher: Vec<Participant>,
    /// Authors.
    #[serde(default, deserialize_with = "de::list")]
    pub authors: Vec<Participant>,
    /// Teams working on the title.
    #[serde(default, deserialize_with = "de::list")]
    pub teams: Vec<TeamRef>,
    /// Upcoming episodes.
    #[serde(default, deserialize_with = "de::list")]
    pub episodes_schedule: Vec<EpisodeSchedule>,
    /// ISO release date.
    #[serde(default, rename = "releaseDate", deserialize_with = "de::opt_string")]
    pub release_date: Option<String>,
    /// Licensed titles may have no own-CDN video.
    #[serde(default, deserialize_with = "de::lenient")]
    pub is_licensed: Option<bool>,
    /// The current user's bookmark.
    #[serde(default, rename = "userBookmark", deserialize_with = "de::lenient")]
    pub user_bookmark: Option<UserBookmarkRef>,
}

/// Related title (sequel, prequel, source …).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct RelatedEntry {
    /// Relation kind.
    #[serde(default, deserialize_with = "de::lenient")]
    pub related_type: Option<LabeledId>,
    /// The related title.
    #[serde(default)]
    pub media: AnimeSummary,
}

/// Similar title recommendation.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SimilarEntry {
    /// Free-form reason.
    #[serde(default, deserialize_with = "de::string")]
    pub similar: String,
    /// The title.
    #[serde(default)]
    pub media: AnimeSummary,
}

/// User avatar.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Avatar {
    /// Avatar URL.
    #[serde(default, deserialize_with = "de::string")]
    pub url: String,
}

/// Authenticated user.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct User {
    /// User id.
    #[serde(default, deserialize_with = "de::int")]
    pub id: i64,
    /// Display name.
    #[serde(default, deserialize_with = "de::string")]
    pub username: String,
    /// Avatar.
    #[serde(default, deserialize_with = "de::lenient")]
    pub avatar: Option<Avatar>,
}

/// Bookmark folder ("Смотрю", "Запланировано" …).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct BookmarkFolder {
    /// Folder id (used as `status`).
    #[serde(default, deserialize_with = "de::int")]
    pub id: i64,
    /// Name.
    #[serde(default, deserialize_with = "de::string")]
    pub name: String,
    /// Colour as CSS string.
    #[serde(default, deserialize_with = "de::opt_string")]
    pub color: Option<String>,
    /// Number of titles.
    #[serde(default, deserialize_with = "de::int")]
    pub count: i64,
    /// Sort order.
    #[serde(default, deserialize_with = "de::int")]
    pub order: i64,
    /// Sites the folder belongs to.
    #[serde(default, deserialize_with = "de::list")]
    pub site_ids: Vec<i64>,
}

/// Extra bookmark data.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct BookmarkMeta {
    /// Number of the last watched episode.
    #[serde(default, deserialize_with = "de::opt_float")]
    pub item_number: Option<f64>,
}

/// Title inside a bookmark folder.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Bookmark {
    /// Bookmark id.
    #[serde(default, deserialize_with = "de::int")]
    pub id: i64,
    /// Title id.
    #[serde(default, deserialize_with = "de::int")]
    pub media_id: i64,
    /// Folder id.
    #[serde(default, deserialize_with = "de::int")]
    pub status: i64,
    /// Last change.
    #[serde(default, deserialize_with = "de::opt_string")]
    pub updated_at: Option<String>,
    /// Progress info.
    #[serde(default, deserialize_with = "de::lenient")]
    pub meta: Option<BookmarkMeta>,
    /// The title.
    #[serde(default)]
    pub media: AnimeSummary,
}

/// Dictionary entry with site ids.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct DictEntry {
    /// Id.
    #[serde(default, deserialize_with = "de::int")]
    pub id: i64,
    /// Label (`label` or `name` on the wire).
    #[serde(default, alias = "name", deserialize_with = "de::string")]
    pub label: String,
    /// Sites where the entry applies.
    #[serde(default, deserialize_with = "de::list")]
    pub site_ids: Vec<i64>,
}

/// Video server (`main` → `https://video1.cdnlibs.org/.аs/`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct VideoServer {
    /// Server id referenced by `Player::video_domain`.
    #[serde(default, deserialize_with = "de::string")]
    pub id: String,
    /// Display label.
    #[serde(default, deserialize_with = "de::string")]
    pub label: String,
    /// Root URL.
    #[serde(default, deserialize_with = "de::string")]
    pub url: String,
}

/// Dictionaries used by filters and the player.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Constants {
    /// Genres (anime only).
    #[serde(default, deserialize_with = "de::list")]
    pub genres: Vec<DictEntry>,
    /// Tags (anime only).
    #[serde(default, deserialize_with = "de::list")]
    pub tags: Vec<DictEntry>,
    /// Formats.
    #[serde(default, deserialize_with = "de::list")]
    pub types: Vec<DictEntry>,
    /// Statuses.
    #[serde(default, deserialize_with = "de::list")]
    pub status: Vec<DictEntry>,
    /// Age ratings.
    #[serde(default, rename = "ageRestriction", deserialize_with = "de::list")]
    pub age_restriction: Vec<DictEntry>,
    /// Video servers.
    #[serde(default, rename = "videoServers", deserialize_with = "de::list")]
    pub video_servers: Vec<VideoServer>,
}

/// Comment votes.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Votes {
    /// Upvotes.
    #[serde(default, deserialize_with = "de::int")]
    pub up: i64,
    /// Downvotes.
    #[serde(default, deserialize_with = "de::int")]
    pub down: i64,
}

/// Comment on a title or an episode (HTML body).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Comment {
    /// Comment id.
    #[serde(default, deserialize_with = "de::int")]
    pub id: i64,
    /// Thread root id (null for root comments).
    #[serde(default, deserialize_with = "de::lenient")]
    pub root_id: Option<i64>,
    /// Direct parent id.
    #[serde(default, deserialize_with = "de::lenient")]
    pub parent_comment: Option<i64>,
    /// Nesting level.
    #[serde(default, deserialize_with = "de::int")]
    pub comment_level: i64,
    /// HTML body.
    #[serde(default, deserialize_with = "de::string")]
    pub comment: String,
    /// ISO time.
    #[serde(default, deserialize_with = "de::string")]
    pub created_at: String,
    /// Author.
    #[serde(default, deserialize_with = "de::lenient")]
    pub user: Option<User>,
    /// Votes.
    #[serde(default, deserialize_with = "de::lenient")]
    pub votes: Option<Votes>,
}

/// One page of comments: roots and their replies (flat, linked by root_id).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CommentsPage {
    /// Root comments.
    pub root: Vec<Comment>,
    /// Replies of those roots.
    pub replies: Vec<Comment>,
    /// 1-based page.
    pub page: u32,
    /// Another page exists.
    pub has_next: bool,
}

/// Normalised page of results.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Page<T> {
    /// Items of this page.
    pub items: Vec<T>,
    /// 1-based page number.
    pub page: u32,
    /// Whether another page exists.
    pub has_next: bool,
    /// Catalog seed for stable ordering.
    pub seed: Option<String>,
}

/// Catalog filter coming from the UI.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct CatalogFilter {
    /// Text search.
    pub q: Option<String>,
    /// 1-based page.
    pub page: Option<u32>,
    /// Sort key (`rating_score`, `rate_avg`, `views`, `releaseDate`, `last_episode_at`, …).
    pub sort_by: Option<String>,
    /// `asc` / `desc`.
    pub sort_type: Option<String>,
    /// Format ids.
    pub types: Vec<i64>,
    /// Status ids.
    pub status: Vec<i64>,
    /// Genre ids that must be present.
    pub genres: Vec<i64>,
    /// Genre ids that must be absent.
    pub genres_exclude: Vec<i64>,
    /// Tag ids that must be present.
    pub tags: Vec<i64>,
    /// Tag ids that must be absent.
    pub tags_exclude: Vec<i64>,
    /// Age rating ids.
    pub age_restriction: Vec<i64>,
    /// Release year range.
    pub year_min: Option<i32>,
    /// Release year range.
    pub year_max: Option<i32>,
    /// Minimum average score.
    pub rating_min: Option<f64>,
    /// Minimum number of votes.
    pub votes_min: Option<i64>,
    /// Only titles in these folders.
    pub bookmarks: Vec<i64>,
    /// Exclude titles in these folders.
    pub bookmarks_exclude: Vec<i64>,
    /// Stable-order seed.
    pub seed: Option<String>,
}

/// Converts a ProseMirror-like rich document to plain text with paragraph breaks.
///
/// # Arguments
/// * `doc` – rich document (`{type, content, text}` tree) or a plain string.
///
/// # Returns
/// Trimmed plain text.
pub fn doc_to_text(doc: &Value) -> String {
    /// Recursive walker that appends text and paragraph breaks.
    fn walk(n: &Value, out: &mut String) {
        if let Some(s) = n.as_str() {
            out.push_str(s);
            return;
        }
        let ty = n.get("type").and_then(Value::as_str).unwrap_or_default();
        match ty {
            "text" => out.push_str(n.get("text").and_then(Value::as_str).unwrap_or_default()),
            "hardBreak" => out.push('\n'),
            _ => {
                if let Some(children) = n.get("content").and_then(Value::as_array) {
                    for c in children {
                        walk(c, out);
                    }
                }
                if matches!(ty, "paragraph" | "heading" | "blockquote" | "listItem") {
                    out.push('\n');
                }
            }
        }
    }
    let mut out = String::new();
    walk(doc, &mut out);
    out.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rich_doc_to_text() {
        let d = json!({"type":"doc","content":[
            {"type":"paragraph","content":[{"type":"text","text":"Первая"},{"type":"hardBreak"},{"type":"text","text":"строка"}]},
            {"type":"paragraph","content":[{"type":"text","text":"Вторая"}]}
        ]});
        assert_eq!(doc_to_text(&d), "Первая\nстрока\nВторая");
        assert_eq!(doc_to_text(&json!("plain")), "plain");
    }

    #[test]
    fn parses_real_episode_payload() {
        let raw = r#"{"id":671608,"episode_id":146867,"player":"Animelib","translation_type":{"id":1,"label":"Субтитры"},
          "team":{"id":5,"name":"Crunchyroll.Subtitles","cover":null},"video_domain":"main","timecode":[],
          "subtitles":[{"id":1,"format":"vtt","src":"https://x/y.vtt"}],
          "video":{"id":173683,"quality":[{"href":"/uploads/a_1080.mp4","quality":1080,"bitrate":3000}]}}"#;
        let p: Player = serde_json::from_str(raw).expect("player");
        assert_eq!(p.video.as_ref().map(|v| v.quality[0].quality), Some(1080));
        assert_eq!(p.subtitles[0].format, "vtt");
        assert_eq!(p.team.as_ref().map(|t| t.name.as_str()), Some("Crunchyroll.Subtitles"));
    }

    #[test]
    fn details_flatten_and_serialize_wire_names() {
        let raw = r#"{"id":1,"name":"N","slug_url":"1--n","type":{"id":16,"label":"TV"},"summary":{"type":"doc","content":[]},
          "genres":[{"id":3,"name":"Драма"}],"rating":{"average":"9.1","votes":"12"}}"#;
        let d: AnimeDetails = serde_json::from_str(raw).expect("details");
        assert_eq!(d.base.kind.as_ref().map(|k| k.id), Some(16));
        assert_eq!(d.base.rating.as_ref().map(|r| r.votes), Some(12));
        let v = serde_json::to_value(&d).expect("ser");
        assert_eq!(v["type"]["label"], "TV");
        assert!(v.get("summary").is_none());
        assert_eq!(v["genres"][0]["name"], "Драма");
    }

    #[test]
    fn catalog_filter_accepts_partial_camel_case() {
        let f: CatalogFilter = serde_json::from_str(r#"{"q":"x","genresExclude":[1],"yearMin":2020}"#).expect("filter");
        assert_eq!(f.genres_exclude, vec![1]);
        assert_eq!(f.year_min, Some(2020));
        assert!(f.types.is_empty());
    }
}
