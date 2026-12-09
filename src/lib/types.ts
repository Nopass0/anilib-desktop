/**
 * TypeScript mirror of the Rust models (`src-tauri/src/api/models.rs` and friends).
 * @module types
 */

export interface Cover {
  thumbnail: string;
  default: string;
  md: string;
}

export interface LabeledId {
  id: number;
  label: string;
}

export interface Rating {
  average: string;
  averageFormated: string;
  votes: number;
  votesFormated: string;
  user: number;
}

export interface EpisodeStatus {
  id: string;
  label: string;
}

export interface TeamRef {
  id: number;
  name: string;
  cover: Cover | null;
}

export interface VideoQuality {
  href: string;
  quality: number;
  bitrate: number;
}

export interface VideoInfo {
  id: number;
  quality: VideoQuality[];
}

export interface Subtitle {
  id: number;
  format: string;
  src: string;
}

export interface Player {
  id: number;
  episode_id: number;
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

export interface LatestItems {
  count: number;
  items: Episode[];
}

export interface SummaryMetadata {
  latest_items: LatestItems | null;
  last_item: Episode | null;
}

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

export interface Taxon {
  id: number;
  name: string;
}

export interface Participant {
  id: number;
  name: string;
  rus_name: string | null;
}

export interface EpisodeSchedule {
  number: string;
  airing_at: string;
}

export interface UserBookmarkRef {
  id: number;
  status: number;
}

export interface AnimeDetails extends AnimeSummary {
  otherNames: string[];
  background: { url: string } | null;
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

export interface RelatedEntry {
  related_type: LabeledId | null;
  media: AnimeSummary;
}

export interface SimilarEntry {
  similar: string;
  media: AnimeSummary;
}

export interface User {
  id: number;
  username: string;
  avatar: { url: string } | null;
}

export interface BookmarkFolder {
  id: number;
  name: string;
  color: string | null;
  count: number;
  order: number;
  site_ids: number[];
}

export interface Bookmark {
  id: number;
  media_id: number;
  status: number;
  updated_at: string | null;
  meta: { item_number: number | null } | null;
  media: AnimeSummary;
}

export interface DictEntry {
  id: number;
  label: string;
  site_ids: number[];
}

export interface VideoServer {
  id: string;
  label: string;
  url: string;
}

export interface Constants {
  genres: DictEntry[];
  tags: DictEntry[];
  types: DictEntry[];
  status: DictEntry[];
  ageRestriction: DictEntry[];
  videoServers: VideoServer[];
}

export interface Page<T> {
  items: T[];
  page: number;
  hasNext: boolean;
  seed: string | null;
}

export type SortBy = "rating_score" | "rate_avg" | "views" | "episodes_count" | "releaseDate" | "last_episode_at" | "created_at" | "name" | "rus_name";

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

export type Theme = string;
export type OcrLang = "ja" | "en";

export interface OcrSettings {
  langs: OcrLang[];
  intervalMs: number;
  ignoreBottom: number;
  autoTranslate: boolean;
  maxWidth: number;
}

export interface TranslatorConfig {
  engine: "builtin" | "external";
  endpoint: string;
  model: string;
  targetLang: string;
}

export type ParallaxRenderMode = "moge3d" | "gsplat3d" | "figure3d" | "combo3d" | "scene3d" | "parallax2d";

/** 3D parallax settings for covers, episode thumbnails and paused video frames. */
export interface ParallaxSettings {
  enabled: boolean;
  /** 0..1 shift multiplier. */
  intensity: number;
  /** Base shift in CSS px at intensity 1. */
  shift: number;
  /** Use neural depth + multi-plateau 3D reconstruction (true) or studio relief (false). */
  useDepth: boolean;
  /** Enable 3D parallax on episode preview thumbnails. */
  episodeThumbs: boolean;
  /** Enable live 3D parallax on the current frame when an episode is paused. */
  pausedVideo: boolean;
  /** Upscale low-res anime covers & previews (`realesr-animevideov3` + GPU bicubic/CAS). */
  upscale: boolean;
  /** Prefer GPU execution first, falling back to multi-threaded CPU. */
  preferGpu: boolean;
  /** `"moge3d"`, `"gsplat3d"`, `"figure3d"`, `"combo3d"`, or `"parallax2d"`. */
  renderMode: ParallaxRenderMode;
  /** 0..1 spring tension / elasticity (`0` = soft plush float, `1` = snappy taut spring). */
  tension: number;
  /** Let the AI Decision Engine automatically tailor per-image multi-layer effects & tension. */
  autoEffects: boolean;
  /** Smooth ambient 3D breathing & gentle orbital drift even when the mouse is idle/absent. */
  autoMotion: boolean;
}

/** Experimental GPU Sakuga Engine settings (real-time frame interpolation + Anime4K/FSR video upscaling). */
export interface SakugaSettings {
  /** Master opt-in switch (off by default as an experimental GPU feature). */
  enabled: boolean;
  /** 0..1 motion-compensated intermediate frame interpolation strength. */
  interpolation: number;
  /** 0..1 Anime4K neural line-thinning + FSR EASU/RCAS spatial upscaling strength. */
  upscale: number;
}

/** D3-Omni smart adaptive viewer features powered by real-time scene analysis. */
export interface D3SmartSettings {
  /** Dynamically sharpen anime ink & motion energy during sakuga cuts. */
  actionBoost: boolean;
  /** Soften harsh strobe/white flashes automatically for comfort. */
  flashGuard: boolean;
  /** Sync subtle ambient glow around the player with scene palette. */
  ambilight: boolean;
}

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
  effect: string;
  surfaceOpacity: number;
  /** Parallax on the title cover. */
  parallax: ParallaxSettings;
  /** Experimental GPU Sakuga Engine (video frame interpolation + Anime4K/FSR upscaling). */
  sakuga: SakugaSettings;
  /** D3-Omni smart adaptive player enhancements (Action Boost, Flash Guard, Ambilight). */
  d3Smart: D3SmartSettings;
  /** Whether the first-run onboarding wizard has been completed or dismissed. */
  onboardingCompleted: boolean;
}

export type { SubtitleStyle } from "./subtitles";
import type { SubtitleStyle } from "./subtitles";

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

export interface ClipRecord extends ClipMeta {
  id: string;
  path: string;
  size: number;
  createdAt: number;
}

export interface AudioSettings {
  enabled: boolean;
  preset: string;
  gains: number[];
  stereoWidth: number;
  normalize: boolean;
  boost: number;
}

// ───────────── media ─────────────

export interface StreamInfo {
  assetId: string;
  streamUrl: string;
  total: number;
  cached: number;
  offline: boolean;
}

export interface AssetProgress {
  assetId: string;
  have: number;
  total: number;
  spans: Array<[number, number]>;
  role: "playback" | "prefetch" | "download";
}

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

export type DownloadStatus = "queued" | "downloading" | "done" | "error" | "cancelled";

export interface DownloadRecord extends DownloadRequest {
  id: string;
  status: DownloadStatus;
  received: number;
  total: number;
  filePath: string | null;
  error: string | null;
  createdAt: number;
}

export interface CacheUsage {
  bytes: number;
  files: number;
  limit: number;
}

// ───────────── OCR / translation ─────────────

export interface OcrRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface OcrBlock {
  text: string;
  lang: OcrLang;
  rect: OcrRect;
  lineHeight: number;
  color: string;
  outline: string;
}

export interface OcrResult {
  blocks: OcrBlock[];
  unchanged: boolean;
  elapsedMs: number;
}

export interface OcrStatus {
  supported: boolean;
  installed: string[];
  japanese: boolean;
  english: boolean;
}

export interface TranslatorStatus {
  reachable: boolean;
  models: string[];
  modelFound: boolean;
  error: string | null;
}

// ───────────── history ─────────────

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

export interface VideoFilter {
  enabled: boolean;
  preset: string;
  brightness: number;
  contrast: number;
  saturation: number;
  gamma: number;
  warmth: number;
  tint: number;
  hue: number;
  shadows: number;
  mono: number;
  sepia: number;
  fade: number;
  vignette: number;
  grain: number;
  highlights: number;
  adaptive: number;
  sharpness: number;
  autoNight: boolean;
}

/** Built-in model id: translators (`ja-en`, `en-ru`), 3D geometry (`depth`, `depth-mini`, `moge`, `triposr`), anime upscaler (`upscale`), and D3 decision model (`decide`). */
export type ModelId = "ja-en" | "en-ru" | "depth" | "depth-mini" | "moge" | "triposr" | "upscale" | "decide";

/** Install state of a model. */
export interface ModelState {
  id: ModelId;
  installed: boolean;
  bytes: number;
}

/** Built-in offline model status. */
export interface MtStatus {
  models: ModelState[];
  /** All translation models (`ja-en` + `en-ru`) installed. */
  ready: boolean;
  /** Any 3D geometry model (`moge`, `depth`, or `depth-mini`) installed. */
  depthReady?: boolean;
  /** Microsoft MoGe-2 Normal FP16 (`moge`) installed. */
  mogeReady?: boolean;
  /** TripoSR 3D character figure model (`triposr`) installed. */
  triposrReady?: boolean;
  /** Real-ESRGAN AnimeVideo-v3 model (`upscale`) installed. */
  upscaleReady?: boolean;
  /** D3-Edge (`vllm-sr/d3-edge`) multimodal decision model (`decide`) installed. */
  decideReady?: boolean;
  /** Human-readable active ML compute backend (`GPU` vs multi-threaded `CPU`). */
  computeBackend?: string;
  downloading: boolean;
}

export interface ModelProgress {
  id: ModelId;
  file: string;
  received: number;
  total: number;
  overall: number;
  done: boolean;
}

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

export interface CommentsPage {
  root: Comment[];
  replies: Comment[];
  page: number;
  hasNext: boolean;
}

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
