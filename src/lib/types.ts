/**
 * TypeScript mirror of the Rust models (`src-tauri/src/api/models.rs` and friends).
 * Keep in sync: wire names (snake_case / camelCase mix) are preserved exactly.
 * @module types
 */

/** Image set (cover / logo). */
export interface Cover {
  thumbnail: string;
  default: string;
  md: string;
}

/** `{ id, label }` dictionary entry. */
export interface LabeledId {
  id: number;
  label: string;
}

/** Aggregated rating. */
export interface Rating {
  /** Average 0–10 as string. */
  average: string;
  averageFormated: string;
  votes: number;
  votesFormated: string;
  /** Current user's score (0 = not rated). */
  user: number;
}

/** Episode status. */
export interface EpisodeStatus {
  id: string;
  label: string;
}

/** Dubbing / subtitle team. */
export interface TeamRef {
  id: number;
  name: string;
  cover: Cover | null;
}

/** One own-CDN quality variant. */
export interface VideoQuality {
  /** Path relative to the video server root. */
  href: string;
  /** 1080 / 720 / 480 / 360. */
  quality: number;
  /** kbit/s. */
  bitrate: number;
}

/** Own-CDN video. */
export interface VideoInfo {
  id: number;
  quality: VideoQuality[];
}

/** External subtitle file. */
export interface Subtitle {
  id: number;
  /** `vtt` | `ass`. */
  format: string;
  src: string;
}

/** Video source of an episode. */
export interface Player {
  id: number;
  episode_id: number;
  /** `Animelib` (direct mp4 via the Rust proxy) or `Kodik` (iframe). */
  player: string;
  translation_type: LabeledId | null;
  team: TeamRef | null;
  video_domain: string | null;
  src: string | null;
  video: VideoInfo | null;
  subtitles: Subtitle[];
  timecode: unknown[];
  views: number;
}

/** Episode. */
export interface Episode {
  id: number;
  name: string;
  number: string;
  season: string;
  anime_id: number;
  created_at: string | null;
  item_number: number | null;
  status: EpisodeStatus | null;
  players: Player[] | null;
}

/** New episodes attached to a feed item. */
export interface LatestItems {
  count: number;
  items: Episode[];
}

/** List item metadata. */
export interface SummaryMetadata {
  latest_items: LatestItems | null;
  last_item: Episode | null;
}

/** Title in lists. */
export interface AnimeSummary {
  id: number;
  name: string;
  rus_name: string | null;
  eng_name: string | null;
  slug_url: string;
  model: string;
  cover: Cover | null;
  ageRestriction: LabeledId | null;
  type: LabeledId | null;
  rating: Rating | null;
  status: LabeledId | null;
  releaseDateString: string | null;
  shiki_rate: number | null;
  last_item_at: string | null;
  metadata: SummaryMetadata | null;
}

/** Genre / tag reference. */
export interface Taxon {
  id: number;
  name: string;
}

/** Studio / author. */
export interface Participant {
  id: number;
  name: string;
  rus_name: string | null;
}

/** Planned episode. */
export interface EpisodeSchedule {
  number: string;
  airing_at: string;
}

/** The user's bookmark of a title. */
export interface UserBookmarkRef {
  id: number;
  status: number;
}

/** Full title page. */
export interface AnimeDetails extends AnimeSummary {
  otherNames: string[];
  background: { url: string } | null;
  /** Plain-text description. */
  description: string;
  genres: Taxon[];
  tags: Taxon[];
  publisher: Participant[];
  authors: Participant[];
  teams: TeamRef[];
  episodes_schedule: EpisodeSchedule[];
  releaseDate: string | null;
  is_licensed: boolean | null;
  userBookmark: UserBookmarkRef | null;
}

/** Related title. */
export interface RelatedEntry {
  related_type: LabeledId | null;
  media: AnimeSummary;
}

/** Similar title. */
export interface SimilarEntry {
  similar: string;
  media: AnimeSummary;
}

/** Logged-in user. */
export interface User {
  id: number;
  username: string;
  avatar: { url: string } | null;
}

/** Bookmark folder. */
export interface BookmarkFolder {
  id: number;
  name: string;
  color: string | null;
  count: number;
  order: number;
  site_ids: number[];
}

/** Title in a folder. */
export interface Bookmark {
  id: number;
  media_id: number;
  status: number;
  updated_at: string | null;
  meta: { item_number: number | null } | null;
  media: AnimeSummary;
}

/** Dictionary entry. */
export interface DictEntry {
  id: number;
  label: string;
  site_ids: number[];
}

/** Video server. */
export interface VideoServer {
  id: string;
  label: string;
  url: string;
}

/** Dictionaries. */
export interface Constants {
  genres: DictEntry[];
  tags: DictEntry[];
  types: DictEntry[];
  status: DictEntry[];
  ageRestriction: DictEntry[];
  videoServers: VideoServer[];
}

/** Page of results. */
export interface Page<T> {
  items: T[];
  page: number;
  hasNext: boolean;
  seed: string | null;
}

/** Catalog sort keys. */
export type SortBy = "rating_score" | "rate_avg" | "views" | "episodes_count" | "releaseDate" | "last_episode_at" | "created_at" | "name" | "rus_name";

/** Catalog filter (mirrors Rust `CatalogFilter`, all optional). */
export interface CatalogFilter {
  q?: string;
  page?: number;
  sortBy?: SortBy;
  sortType?: "asc" | "desc";
  types?: number[];
  status?: number[];
  genres?: number[];
  genresExclude?: number[];
  tags?: number[];
  tagsExclude?: number[];
  ageRestriction?: number[];
  yearMin?: number;
  yearMax?: number;
  ratingMin?: number;
  votesMin?: number;
  bookmarks?: number[];
  bookmarksExclude?: number[];
  seed?: string;
}

// ───────────── settings ─────────────

/** Colour theme. */
/** Colour theme id (see `lib/themes.ts`). */
export type Theme = string;
/** OCR recogniser language. */
export type OcrLang = "ja" | "en";

/** OCR preferences. */
export interface OcrSettings {
  langs: OcrLang[];
  intervalMs: number;
  ignoreBottom: number;
  autoTranslate: boolean;
  maxWidth: number;
}

/** Local translator settings. */
export interface TranslatorConfig {
  /** `builtin` (offline, inside the app) or `external` (OpenAI-compatible server). */
  engine: "builtin" | "external";
  endpoint: string;
  model: string;
  targetLang: string;
}

/** All settings. */
export interface Settings {
  theme: Theme;
  waves: boolean;
  waveIntensity: number;
  reduceMotion: boolean;
  videoNightFilter: boolean;
  preferredQuality: number;
  preferredTeam: string | null;
  preferredTranslation: number | null;
  autoplayNext: boolean;
  prefetchCount: number;
  prefetchMaxQuality: boolean;
  connections: number;
  cacheLimitGb: number;
  downloadsDir: string | null;
  skipSeconds: number;
  ocr: OcrSettings;
  translator: TranslatorConfig;
  videoFilter: VideoFilter;
  audio: AudioSettings;
  /** 0 = automatic by window width. */
  uiScale: number;
  cardSize: "s" | "m" | "l" | "xl";
  startPage: "home" | "catalog" | "lists";
  animations: "full" | "reduced" | "none";
  seekStep: number;
  autoSkipOpening: boolean;
  seekPreview: boolean;
  cacheMaxAgeDays: number;
  imageCacheMb: number;
  notifyDownloads: boolean;
  dimOpacity: number;
  dimOtherScreens: boolean;
  subtitles: SubtitleStyle;
  clips: ClipSettings;
  /** Background effect: `auto` | `none` | `waves` | `particles` | `aurora`. */
  effect: string;
  /** Panel opacity 0.5..1. */
  surfaceOpacity: number;
}

/** Subtitle style (mirrors Rust `SubtitleStyle`). */
export type { SubtitleStyle } from "./subtitles";
import type { SubtitleStyle } from "./subtitles";

/** Clip export preferences (mirrors Rust `ClipSettings`). */
export interface ClipSettings {
  dir: string | null;
  height: number;
  fps: number;
  bitrate: number;
  watermark: boolean;
  subtitles: boolean;
  transition: "none" | "fade" | "zoom" | "blur" | string;
  blurFill: boolean;
}

/** Metadata of a rendered clip. */
export interface ClipMeta {
  animeId: number;
  slugUrl: string;
  title: string;
  cover: string | null;
  episodeId: number;
  episodeNumber: string;
  team: string;
  quality: number;
  start: number;
  end: number;
  width: number;
  height: number;
  ext: "mp4" | "webm";
  caption: string;
}

/** Saved clip. */
export interface ClipRecord extends ClipMeta {
  id: string;
  path: string;
  size: number;
  createdAt: number;
}

/** Player audio processing (mirrors Rust `AudioSettings`). */
export interface AudioSettings {
  enabled: boolean;
  preset: string;
  /** 10 band gains in dB. */
  gains: number[];
  /** 0 mono … 1 original … 2 wide. */
  stereoWidth: number;
  normalize: boolean;
  /** dB 0..12. */
  boost: number;
}

// ───────────── media ─────────────

/** Result of opening a source. */
export interface StreamInfo {
  assetId: string;
  streamUrl: string;
  total: number;
  cached: number;
  offline: boolean;
}

/** Progress of a chunked asset. */
export interface AssetProgress {
  assetId: string;
  have: number;
  total: number;
  /** Present spans as fractions `[start, end]`. */
  spans: Array<[number, number]>;
  role: "playback" | "prefetch" | "download";
}

/** Download request. */
export interface DownloadRequest {
  url: string;
  animeId: number;
  slugUrl: string;
  title: string;
  cover: string | null;
  episodeId: number;
  episodeNumber: string;
  team: string;
  quality: number;
}

/** Download lifecycle. */
export type DownloadStatus = "queued" | "downloading" | "done" | "error" | "cancelled";

/** Download entry. */
export interface DownloadRecord extends DownloadRequest {
  id: string;
  status: DownloadStatus;
  received: number;
  total: number;
  filePath: string | null;
  error: string | null;
  createdAt: number;
}

/** Cache usage. */
export interface CacheUsage {
  bytes: number;
  files: number;
  limit: number;
}

// ───────────── OCR / translation ─────────────

/** Rectangle as fractions of the frame. */
export interface OcrRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** Recognised text block. */
export interface OcrBlock {
  text: string;
  lang: OcrLang;
  rect: OcrRect;
  /** Line height as a fraction of frame height. */
  lineHeight: number;
  /** Estimated text colour. */
  color: string;
  /** Estimated outline/background colour. */
  outline: string;
}

/** OCR result. */
export interface OcrResult {
  blocks: OcrBlock[];
  unchanged: boolean;
  elapsedMs: number;
}

/** OCR availability. */
export interface OcrStatus {
  supported: boolean;
  installed: string[];
  japanese: boolean;
  english: boolean;
}

/** Translator health. */
export interface TranslatorStatus {
  reachable: boolean;
  models: string[];
  modelFound: boolean;
  error: string | null;
}

// ───────────── history ─────────────

/** Watch progress of an episode. */
export interface WatchEntry {
  animeId: number;
  slugUrl: string;
  title: string;
  cover: string | null;
  episodeId: number;
  episodeNumber: string;
  position: number;
  duration: number;
  updatedAt: number;
}

// ───────────── video filter / translation models / comments / checkpoints ─────────────

/** Player picture filter (mirrors Rust `VideoFilter`). */
export interface VideoFilter {
  enabled: boolean;
  /** `off` | `night` | `cinema` | `vivid` | `soft` | `custom`. */
  preset: string;
  /** −1..1. */
  brightness: number;
  /** −1..1. */
  contrast: number;
  /** −1..1. */
  saturation: number;
  /** 0.5..2, 1 = neutral. */
  gamma: number;
  /** −1..1 colour temperature (− cooler, + warmer). */
  warmth: number;
  /** −1..1 tint (− green, + magenta). */
  tint: number;
  /** −1..1 hue rotation (±180°). */
  hue: number;
  /** −1..1 shadows lift / deepen. */
  shadows: number;
  /** 0..1 black-and-white. */
  mono: number;
  /** 0..1 sepia. */
  sepia: number;
  /** 0..1 faded blacks (matte). */
  fade: number;
  /** 0..1 vignette. */
  vignette: number;
  /** 0..1 film grain. */
  grain: number;
  /** 0..1 soft compression of bright areas. */
  highlights: number;
  /** 0..1 adaptive tone strength on bright frames. */
  adaptive: number;
  /** 0..1 sharpening. */
  sharpness: number;
  /** Night preset automatically 21:00–7:00. */
  autoNight: boolean;
}

/** Built-in translation model id. */
export type ModelId = "ja-en" | "en-ru";

/** Install state of a model. */
export interface ModelState {
  id: ModelId;
  installed: boolean;
  bytes: number;
}

/** Built-in translator status. */
export interface MtStatus {
  models: ModelState[];
  ready: boolean;
  downloading: boolean;
}

/** Model download progress event. */
export interface ModelProgress {
  id: ModelId;
  file: string;
  received: number;
  total: number;
  overall: number;
  done: boolean;
}

/** Comment (HTML body). */
export interface Comment {
  id: number;
  root_id: number | null;
  parent_comment: number | null;
  comment_level: number;
  comment: string;
  created_at: string;
  user: User | null;
  votes: { up: number; down: number } | null;
}

/** Page of comments. */
export interface CommentsPage {
  root: Comment[];
  replies: Comment[];
  page: number;
  hasNext: boolean;
}

/** Saved moment in an episode. */
export interface Checkpoint {
  id: string;
  animeId: number;
  slugUrl: string;
  title: string;
  episodeId: number;
  episodeNumber: string;
  time: number;
  note: string;
  createdAt: number;
}
