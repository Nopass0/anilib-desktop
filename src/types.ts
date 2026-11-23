/**
 * Strict TypeScript models of the AnimeLib (lib.social) API responses.
 * Field names intentionally mirror the wire format (snake_case / camelCase mix) so that
 * responses can be passed through without remapping.
 * @module types
 */

/** Numeric id of the anime site inside the lib.social network (`Site-Id` header). */
export const ANIME_SITE_ID = 5 as const;

/** Image set returned for covers, avatars and team logos. */
export interface Cover {
  /** Storage filename (may be `null` for placeholders). */
  filename: string | null;
  /** Small preview (~150px wide). */
  thumbnail: string;
  /** Default full-size cover. */
  default: string;
  /** Medium-size cover. */
  md: string;
}

/** Background (hero) image of a title page. */
export interface Background {
  filename: string | null;
  url: string;
}

/** Generic `{ id, label }` dictionary entry. */
export interface LabeledId {
  id: number;
  label: string;
}

/** Aggregated site rating of a title. */
export interface Rating {
  /** Average score 0–10 as a decimal string, e.g. `"9.35"`. */
  average: string;
  /** Average score rounded for display, e.g. `"9.4"`. */
  averageFormated: string;
  /** Number of votes. */
  votes: number;
  /** Votes formatted for display, e.g. `"9.8 K"`. */
  votesFormated: string;
  /** Score put by the authenticated user (0 when unrated / anonymous). */
  user: number;
}

/** Broadcast status of a title. Ids: 1 ongoing, 2 finished, 3 announced. */
export type TitleStatus = LabeledId;
/** Format of a title (TV, Movie, OVA …). */
export type TitleType = LabeledId;
/** Age rating, e.g. `{ id: 2, label: "PG-13" }`. */
export type AgeRestriction = LabeledId;

/** ProseMirror-like rich text document used for descriptions and reviews. */
export interface RichDoc {
  type: string;
  content?: RichDoc[];
  text?: string;
  attrs?: Record<string, unknown>;
  marks?: Array<{ type: string; attrs?: Record<string, unknown> }>;
}

/** Genre or tag reference attached to a title. */
export interface Taxon {
  id: number;
  name: string;
  adult: boolean;
  alert: boolean;
  is_media_spoiler?: boolean;
  is_general_spoiler?: boolean;
}

/** Person (author/director) or publisher (studio) reference. */
export interface Participant {
  id: number;
  slug: string;
  slug_url: string;
  model: string;
  name: string;
  rus_name: string | null;
  alt_name?: string | null;
  cover: Cover;
}

/** Statistic cell of a team (e.g. subscribers count). */
export interface StatCell {
  value: number;
  formated: string;
  short: string;
  label: string;
  tag: string;
}

/** Dubbing / subtitle team. */
export interface Team {
  id: number;
  slug: string;
  slug_url: string;
  model: "team";
  name: string;
  cover: Cover;
  details?: { branch_id: number; is_active: number; subscriptions_count: number | null };
  stats?: StatCell[];
}

/** Scheduled air time of a future episode. */
export interface EpisodeSchedule {
  /** Episode number as string. */
  number: string;
  /** ISO timestamp of the planned release. */
  airing_at: string;
}

/** Common fields of every title returned by list endpoints. */
export interface AnimeSummary {
  id: number;
  /** Romaji / original name. */
  name: string;
  /** Russian title (may be `null`). */
  rus_name: string | null;
  /** English title (may be `null`). */
  eng_name: string | null;
  model: "anime";
  slug: string;
  /** Identifier used in URLs and detail requests: `"<id>--<slug>"`. */
  slug_url: string;
  cover: Cover;
  ageRestriction: AgeRestriction;
  site: number;
  type: TitleType;
  rating: Rating;
  is_licensed?: boolean;
  content_marking: unknown[];
  status: TitleStatus;
  /** Human readable release date (`"29 сентября 2023 г."`), may be empty. */
  releaseDateString: string;
  /** ISO date `YYYY-MM-DD` (only with `fields[]=releaseDate`). */
  releaseDate?: string;
  shikimori_href?: string;
  anilist_id?: number | null;
  anilist_href?: string;
  shiki_rate?: number | null;
  /** Timestamp of the latest episode (only in `latest-updates`). */
  last_item_at?: string;
  /** Extra metadata (latest episodes etc.). */
  metadata?: Record<string, unknown>;
}

/** Full information about a title (`GET /anime/{slug}`), populated by the requested `include` set. */
export interface AnimeDetails extends AnimeSummary {
  otherNames?: string[];
  background?: Background;
  /** Rich-text description. Use {@link docToText} to render it as plain text. */
  summary?: RichDoc;
  genres?: Taxon[];
  tags?: Taxon[];
  authors?: Participant[];
  publisher?: Participant[];
  teams?: Team[];
  franchise?: unknown[];
  moderated?: LabeledId;
  /** Planned releases of upcoming episodes. */
  episodes_schedule?: EpisodeSchedule[];
}

/** Optional blocks that can be requested for a title via `fields[]`. */
export type AnimeInclude =
  | "summary"
  | "genres"
  | "tags"
  | "authors"
  | "publisher"
  | "userRating"
  | "userBookmark"
  | "metadata"
  | "teams"
  | "otherNames"
  | "background"
  | "franchise"
  | "rate"
  | "rate_avg"
  | "releaseDate"
  | "moderated"
  | "episodes"
  | "episodesSchedule";

/** Optional blocks available on list (catalog) requests. */
export type CatalogInclude = "userBookmark" | "rate" | "rate_avg" | "releaseDate" | "moderated" | "anime_status_id";

/** Pagination info of list responses. */
export interface PageMeta {
  current_page?: number;
  page?: number;
  per_page?: number | number[];
  from?: number | null;
  to?: number | null;
  path?: string;
  /** Random seed that keeps catalog order stable across pages. */
  seed?: string;
  has_next_page?: boolean;
  next_page_url?: string | false;
}

/** Normalised page of results. */
export interface Page<T> {
  items: T[];
  /** 1-based page number. */
  page: number;
  /** `true` when another page can be requested. */
  hasNext: boolean;
  /** Catalog seed to pass to the next request for a stable ordering. */
  seed?: string;
  /** Raw pagination meta from the server. */
  meta: PageMeta;
}

/** Player (video source) of an episode. */
export interface EpisodePlayer {
  id: number;
  episode_id: number;
  /** Player kind: `"Animelib"` (own CDN) or `"Kodik"` (embed). */
  player: string;
  translation_type: LabeledId;
  team: Team | null;
  created_at: string;
  views: number;
  /** Embed URL for external players (protocol-relative). */
  src?: string;
  video_domain?: string;
  /** Available own-CDN video qualities (when present). */
  video?: { id: number; quality: Array<{ href: string; quality: number; bitrate?: number }> } | null;
  timecode?: unknown[];
}

/** Episode of a title. */
export interface Episode {
  id: number;
  model: "episodes";
  name: string;
  /** Episode number inside the season (string; may be fractional). */
  number: string;
  number_secondary: string;
  season: string;
  status: { id: string; label: string; abbr: string | null };
  anime_id: number;
  created_at: string;
  /** Sequential index across all seasons (list endpoint only). */
  item_number?: number;
  type?: string;
  /** Available players (only in single-episode and latest-updates responses). */
  players?: EpisodePlayer[];
}

/** Short user reference embedded into comments. */
export interface UserRef {
  id: number;
  username: string;
  avatar: { filename: string | null; url: string };
  premium?: { enabled: boolean };
  [extra: string]: unknown;
}

/** Comment on a title. Replies are returned flat and linked through `root_id`. */
export interface Comment {
  id: number;
  root_id: number | null;
  parent_comment: number | null;
  comment_level: number;
  /** HTML body. */
  comment: string;
  created_at: string;
  created_at_ts: number;
  relation_type: string;
  relation_id: number;
  user: UserRef;
  votes: { up: number; down: number; user: number | null };
  [extra: string]: unknown;
}

/** Response of the comments endpoint: root comments and their replies. */
export interface CommentsPage {
  root: Comment[];
  replies: Comment[];
  page: number;
  hasNext: boolean;
}

/** Comment with nested replies assembled by {@link buildCommentTree}. */
export interface CommentNode extends Comment {
  children: CommentNode[];
}

/** Item of the "similar titles" list. */
export interface SimilarEntry {
  id: number;
  /** Free-form explanation why the title is similar. */
  similar: string;
  user_id: number;
  media: AnimeSummary;
}

/** Item of the "related titles" list (sequels, sources, spin-offs). */
export interface RelatedEntry {
  order: number;
  related_type: LabeledId;
  media: Omit<AnimeSummary, "model"> & { model: string };
}

/** User profile. */
export interface User {
  id: number;
  username: string;
  avatar: { filename: string | null; url: string };
  last_online_at?: string;
  can_view_profile?: boolean;
  can_view_statistics?: boolean;
  [extra: string]: unknown;
}

/** Authenticated user (`/auth/me`). */
export interface AuthUser extends User {
  balance: number;
  gender?: LabeledId;
  points_info?: Record<string, unknown>;
  metadata?: { auth_domains?: Record<string, string> };
}

/** Bookmark folder (list shelf) such as "Watching" or "Planned". */
export interface BookmarkFolder {
  id: number;
  name: string;
  public: boolean;
  notify: boolean;
  color: string;
  textColor: string;
  order: number;
  /** Number of titles in the folder. */
  count: number;
  /** Sites the folder belongs to (anime = 5). */
  site_ids: number[];
  [extra: string]: unknown;
}

/** Bookmark of a title inside a user's list. */
export interface Bookmark {
  id: number;
  type: string;
  media_id: number;
  /** Id of the last watched episode (null when none). */
  item_id: number | null;
  /** Watch progress `"seconds:minutes"` hint of the last episode (opaque). */
  progress: string | null;
  /** Folder id. */
  status: number;
  created_at: string;
  updated_at: string;
  meta: {
    item_number?: number | null;
    rewatches?: number | null;
    comment?: unknown;
    player?: string;
    team?: number;
    translation_type?: number;
    notes?: number;
    [extra: string]: unknown;
  };
  media: AnimeSummary & { metadata?: { last_item?: Episode; [k: string]: unknown } };
}

/** Per-user statistic series (genres, tags, types…). */
export interface UserStats {
  [group: string]: StatCell[] | Array<StatCell & { percent: number }>;
}

/** Genre dictionary entry. */
export interface Genre {
  id: number;
  name: string;
  alt_name: string[];
  dsc: string;
  adult: boolean;
  alert: boolean;
  site_ids: number[];
}

/** Dictionaries returned by `/constants`. */
export interface Constants {
  genres?: Genre[];
  tags?: Genre[];
  types?: Array<LabeledId & { site_ids: number[] }>;
  status?: Array<LabeledId & { site_ids: number[] }>;
  scanlateStatus?: Array<LabeledId & { site_ids: number[] }>;
  ageRestriction?: Array<LabeledId & { site_ids: number[] }>;
  format?: Array<{ id: number; slug: string; name: string; eng_name: string; site_ids: number[] }>;
  imageServers?: unknown[];
  videoServers?: unknown[];
}

/** Review of a title. */
export interface Review {
  id: number;
  model: "review";
  title: string;
  content: RichDoc;
  views: number;
  comments_count: number;
  user: UserRef;
  [extra: string]: unknown;
}

/** Stored OAuth token pair (as kept by the website in `localStorage["auth"].token`). */
export interface OAuthToken {
  token_type: string;
  /** Lifetime in seconds. */
  expires_in: number;
  access_token: string;
  refresh_token: string;
  /** Unix time in ms when the token was issued/refreshed. */
  timestamp: number;
}

/** Convert a rich-text document to plain text. */
export function docToText(doc: RichDoc | undefined | null): string {
  if (!doc) return "";
  const walk = (n: RichDoc): string => {
    if (n.type === "text") return n.text ?? "";
    if (n.type === "hardBreak") return "\n";
    const inner = (n.content ?? []).map(walk).join("");
    return ["paragraph", "heading", "blockquote", "listItem"].includes(n.type) ? inner + "\n" : inner;
  };
  return walk(doc).trim();
}
