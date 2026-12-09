/**
 * Typed wrappers around Tauri `invoke` – one function per Rust command (`src-tauri/src/commands.rs`).
 * Every call either resolves with the typed result or rejects with an {@link AppError}.
 * @module ipc
 */
import type { OpeningMark } from "./opening";
import { invoke } from "@tauri-apps/api/core";
import type {
  Checkpoint, ClipMeta, ClipRecord, CommentsPage, MtStatus,
  AnimeDetails, AnimeSummary, AssetProgress, Bookmark, BookmarkFolder, CacheUsage, CatalogFilter, Constants,
  DownloadRecord, DownloadRequest, Episode, OcrResult, OcrStatus, Page, RelatedEntry, Settings, SimilarEntry,
  StreamInfo, TranslatorConfig, TranslatorStatus, User, WatchEntry,
} from "./types";

/** Error categories produced by the backend (`AppError::kind`). */
export type AppErrorKind =
  | "network" | "http" | "auth" | "blocked" | "io" | "parse" | "ocr" | "translate" | "cancelled" | "other";

/** Serialised backend error. */
export interface AppErrorPayload {
  kind: AppErrorKind;
  message: string;
  status: number | null;
}

/** Error thrown by every IPC wrapper. */
export class AppError extends Error {
  /** Error category. */
  readonly kind: AppErrorKind;
  /** HTTP status for `http` errors. */
  readonly status: number | null;

  /**
   * @param payload Backend error payload.
   */
  constructor(payload: AppErrorPayload) {
    super(payload.message);
    this.name = "AppError";
    this.kind = payload.kind;
    this.status = payload.status;
  }
}

/**
 * Checks whether an unknown value is a backend error payload.
 * @param v Any value.
 * @returns `true` for `{ kind: string, message: string }`.
 */
export function isErrorPayload(v: unknown): v is AppErrorPayload {
  return typeof v === "object" && v !== null && typeof (v as { kind?: unknown }).kind === "string" && typeof (v as { message?: unknown }).message === "string";
}

/**
 * Converts anything thrown by `invoke` into an {@link AppError}.
 * @param e Rejection value (payload object, string or Error).
 * @returns Normalised error.
 */
export function toAppError(e: unknown): AppError {
  if (e instanceof AppError) return e;
  if (isErrorPayload(e)) return new AppError({ kind: e.kind, message: e.message, status: e.status ?? null });
  const message = e instanceof Error ? e.message : typeof e === "string" ? e : "Неизвестная ошибка";
  return new AppError({ kind: "other", message, status: null });
}

/**
 * Calls a command and normalises errors.
 * @param cmd Command name.
 * @param args Arguments (camelCase).
 * @returns Command result.
 * @throws {AppError}
 */
async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    throw toAppError(e);
  }
}

/** Typed API of the backend. */
export const ipc = {
  // settings
  /** @returns Current settings. */
  settingsGet: (): Promise<Settings> => call("settings_get"),
  /** @param settings New settings. @returns Stored (sanitised) settings. */
  settingsSet: (settings: Settings): Promise<Settings> => call("settings_set", { settings }),

  // auth
  /** @returns Logged-in user or `null`. */
  authStatus: (): Promise<User | null> => call("auth_status"),
  /** Opens the official login window. @returns The user after a successful login. */
  authLogin: (): Promise<User> => call("auth_login"),
  /** @param json Raw bearer or session JSON. @returns The verified user; the session is memory-only. */
  authImport: (json: string): Promise<User> => call("auth_import", { json }),
  /** Logs out. */
  authLogout: (): Promise<void> => call("auth_logout"),

  // catalog
  /** @param filter Catalog filter. @returns One page (60 items). */
  catalog: (filter: CatalogFilter): Promise<Page<AnimeSummary>> => call("api_catalog", { filter }),
  /** @param page 1-based page. @returns New releases with `metadata.latest_items`. */
  latest: (page: number): Promise<Page<AnimeSummary>> => call("api_latest", { page }),
  /** @param slug `<id>--<slug>`. @returns Title details. */
  title: (slug: string): Promise<AnimeDetails> => call("api_title", { slug }),
  /** @param slug Title slug. @returns Related titles. */
  relations: (slug: string): Promise<RelatedEntry[]> => call("api_relations", { slug }),
  /** @param slug Title slug. @returns Similar titles. */
  similar: (slug: string): Promise<SimilarEntry[]> => call("api_similar", { slug }),
  /** @param animeId Title id. @returns Episodes (without players). */
  episodes: (animeId: number): Promise<Episode[]> => call("api_episodes", { animeId }),
  /** @param episodeId Episode id. @returns Episode with players. */
  episode: (episodeId: number): Promise<Episode> => call("api_episode", { episodeId }),
  /** @returns Dictionaries. */
  constants: (): Promise<Constants> => call("api_constants"),

  // lists
  /** @returns Bookmark folders. */
  folders: (): Promise<BookmarkFolder[]> => call("api_folders"),
  /**
   * @param folderId Folder id.
   * @param page 1-based page.
   * @param sortBy Sort key.
   * @param q Name filter.
   * @returns Page of bookmarks.
   */
  bookmarks: (folderId: number, page: number, sortBy: string | null, q: string | null): Promise<Page<Bookmark>> =>
    call("api_bookmarks", { folderId, page, sortBy, q }),
  /** @param animeId Title. @param folderId Target folder. */
  /** Puts a title (by slug) into a bookmark folder. */
  setBookmark: (slugUrl: string, folderId: number): Promise<void> => call("api_set_bookmark", { slugUrl, folderId }),
  /** @param bookmarkId Bookmark id. */
  removeBookmark: (bookmarkId: number): Promise<void> => call("api_remove_bookmark", { bookmarkId }),

  // media
  /** @returns Prefix of proxied image URLs. */
  /** @returns Prefix for proxied images (`…/img?u=`). */
  imageBase: (): Promise<string> => call("image_base"),
  /** @returns Prefix for cached/computed cover depth maps (`…/depth?u=`). */
  depthBase: (): Promise<string> => call("depth_base"),
  /** @returns Base URL (`http://127.0.0.1:<port>/<token>`) for `.anlp` 3D parallax routes. */
  parallaxBase: (): Promise<string> => call("parallax_base"),
  /** @param videoDomain Server id. @param href Relative path. @returns Absolute URL. */
  resolveVideo: (videoDomain: string | null, href: string): Promise<string> => call("media_resolve", { videoDomain, href }),
  /** @param url Direct URL. @returns Local stream info. */
  openStream: (url: string, light = false): Promise<StreamInfo> => call("media_open", { url, light }),
  /** @param animeId Title. @param deleteFiles Delete files too. @returns Removed count. */
  downloadRemoveTitle: (animeId: number, deleteFiles: boolean): Promise<number> => call("download_remove_title", { animeId, deleteFiles }),
  /** Opens the always-on-top picture-in-picture window. @param src Stream URL. @param title Caption. @param time Start time. */
  /** Opens the always-on-top PiP window (optionally with a subtitle file). */
  pipOpen: (src: string, title: string, time: number, sub: { src: string; format: string } | null = null): Promise<void> =>
    call("pip_open", { src, title, time, sub: sub?.src ?? null, subFormat: sub?.format ?? null }),
  /** Dims (or restores) other monitors. @param on Enable. @param opacity 0.3..1. */
  dimScreens: (on: boolean, opacity: number): Promise<void> => call("dim_screens", { on, opacity }),
  /** @param assetId Asset id. @returns Progress or `null`. */
  mediaProgress: (assetId: string): Promise<AssetProgress | null> => call("media_progress", { assetId }),
  /** @param urls Upcoming sources in priority order. */
  prefetch: (urls: string[]): Promise<void> => call("media_prefetch", { urls }),
  /** Stops prefetch. */
  stopPrefetch: (): Promise<void> => call("media_stop_prefetch"),
  /** @returns Download list. */
  downloads: (): Promise<DownloadRecord[]> => call("downloads_list"),
  /** @param request What to download. @returns Record. */
  downloadStart: (request: DownloadRequest): Promise<DownloadRecord> => call("download_start", { request }),
  /** @param id Record id. */
  downloadCancel: (id: string): Promise<void> => call("download_cancel", { id }),
  /** @param id Record id. @param deleteFile Delete the file too. */
  downloadRemove: (id: string, deleteFile: boolean): Promise<void> => call("download_remove", { id, deleteFile }),
  /** @returns Downloads folder. */
  downloadsDir: (): Promise<string> => call("downloads_dir"),
  /** @returns Cache usage. */
  cacheUsage: (): Promise<CacheUsage> => call("cache_usage"),
  /** @returns Freed bytes. */
  cacheClear: (): Promise<number> => call("cache_clear"),

  // OCR / translation
  /** @returns OCR availability. */
  ocrStatus: (): Promise<OcrStatus> => call("ocr_status"),
  /**
   * Sends a raw RGBA frame for recognition (binary IPC, no JSON encoding of pixels).
   * @param rgba Pixels.
   * @param width Width.
   * @param height Height.
   * @param force Skip the unchanged-frame shortcut.
   * @returns OCR result.
   */
  ocrFrame: async (rgba: Uint8Array, width: number, height: number, force = false, ahead = false): Promise<OcrResult> => {
    try {
      return await invoke<OcrResult>("ocr_frame", rgba, {
        headers: { "x-width": String(width), "x-height": String(height), "x-force": force ? "1" : "0", "x-ahead": ahead ? "1" : "0" },
      });
    } catch (e) {
      throw toAppError(e);
    }
  },
  /** Forgets the previous frame. */
  ocrReset: (): Promise<void> => call("ocr_reset"),
  /** @param texts Source texts. @param source `ja` | `en`. @returns Translations in the same order. */
  translate: (texts: string[], source: string): Promise<string[]> => call("translate_texts", { texts, source }),
  /** @param config Optional config to test. @returns Server status. */
  translatorStatus: (config: TranslatorConfig | null): Promise<TranslatorStatus> => call("translator_status", { config }),

  /** @returns Built-in translator models state. */
  mtStatus: (): Promise<MtStatus> => call("mt_status"),
  /** Starts downloading built-in translator models (progress via `models://progress`). */
  mtDownload: (): Promise<void> => call("mt_download"),
  /** Starts downloading the Depth Anything V2 FP32 model (~99 MB, progress via `models://progress`). */
  depthDownload: (): Promise<void> => call("depth_download"),
  /** Starts downloading the quantized FP16 mini 3D scene model (~50 MB, progress via `models://progress`). */
  depthMiniDownload: (): Promise<void> => call("depth_mini_download"),
  /** Starts downloading Microsoft MoGe-2 Normal FP16 (~200 MB, metric 3D point cloud + 3D normals). */
  mogeDownload: (): Promise<void> => call("moge_download"),
  /** Starts downloading TripoSR (~1.6 GB, Triplane NeRF single-image 3D character figure model). */
  triposrDownload: (): Promise<void> => call("triposr_download"),
  /** Starts downloading the compact Real-ESRGAN AnimeVideo-v3 upscaler (~2.5 MB, progress via `models://progress`). */
  upscaleDownload: (): Promise<void> => call("upscale_download"),
  /** Starts downloading the D3-Edge (`vllm-sr/d3-edge`) multimodal decision model (progress via `models://progress`). */
  decideDownload: (): Promise<void> => call("decide_download"),

  // comments / checkpoints / thumbnails
  /**
   * @param postId Title or episode id.
   * @param postType `anime` | `episodes`.
   * @param page 1-based page.
   * @param sort `best` | `new`.
   * @returns Page of comments.
   */
  comments: (postId: number, postType: "anime" | "episodes", page: number, sort: "best" | "new"): Promise<CommentsPage> =>
    call("api_comments", { postId, postType, page, sort }),
  /** @param checkpoint Checkpoint (id/createdAt filled by the backend). @returns Saved checkpoint. */
  checkpointAdd: (checkpoint: Checkpoint): Promise<Checkpoint> => call("checkpoint_add", { checkpoint }),
  /** @param animeId Optional title filter. @returns Checkpoints, newest first. */
  /** Marked opening of a title (fingerprints + length), or null. */
  openingGet: (animeId: number): Promise<OpeningMark | null> => call("opening_get", { animeId }),
  /** Saves the opening of a title. */
  openingSet: (animeId: number, mark: OpeningMark): Promise<void> => call("opening_set", { animeId, mark }),
  /** Forgets the opening of a title. */
  openingRemove: (animeId: number): Promise<void> => call("opening_remove", { animeId }),
  checkpointList: (animeId: number | null): Promise<Checkpoint[]> => call("checkpoint_list", { animeId }),
  /** @param id Checkpoint id. */
  checkpointRemove: (id: string): Promise<void> => call("checkpoint_remove", { id }),
  /** @param ids Episode ids. @returns Those that have cached thumbnails. */
  thumbsExisting: (ids: number[]): Promise<number[]> => call("thumbs_existing", { ids }),
  /** @returns Thumbnail URL prefix (append the episode id). */
  thumbBase: (): Promise<string> => call("thumb_base"),
  /**
   * Stores a JPEG thumbnail of an episode.
   * @param jpeg JPEG bytes.
   * @param episodeId Episode id.
   */
  thumbSave: async (jpeg: Uint8Array, episodeId: number): Promise<void> => {
    try {
      await invoke("thumb_save", jpeg, { headers: { "x-episode": String(episodeId) } });
    } catch (e) {
      throw toAppError(e);
    }
  },

  // subtitles / clips / user images
  /** @param url Subtitle URL. @returns File text. */
  /** Writes a diagnostic line into the dev log. */
  debugLog: (message: string): Promise<void> => call("debug_log", { message }),
  subtitleFetch: (url: string): Promise<string> => call("subtitle_fetch", { url }),
  /**
   * Saves a rendered clip.
   * @param bytes Encoded video.
   * @param meta Metadata.
   * @returns Saved record.
   */
  clipSave: async (bytes: Uint8Array, meta: ClipMeta): Promise<ClipRecord> => {
    try {
      return await invoke<ClipRecord>("clip_save", bytes, { headers: { "x-meta": encodeURIComponent(JSON.stringify(meta)) } });
    } catch (e) {
      throw toAppError(e);
    }
  },
  /** @param animeId Optional title filter. @returns Clips, newest first. */
  clipsList: (animeId: number | null): Promise<ClipRecord[]> => call("clips_list", { animeId }),
  /** @param id Clip id. @param deleteFile Delete the file too. */
  clipRemove: (id: string, deleteFile: boolean): Promise<void> => call("clip_remove", { id, deleteFile }),
  /** @param id Clip id. @returns Local playback URL. */
  clipUrl: (id: string): Promise<string> => call("clip_url", { id }),
  /** @returns Clips folder. */
  clipsDir: (): Promise<string> => call("clips_dir"),
  /**
   * Saves a JPEG user image.
   * @param kind `moments` | `clips`.
   * @param name File stem.
   * @param jpeg Bytes.
   */
  userImageSave: async (kind: "moments" | "clips", name: string, jpeg: Uint8Array): Promise<void> => {
    try {
      await invoke("user_image_save", jpeg, { headers: { "x-kind": kind, "x-name": name } });
    } catch (e) {
      throw toAppError(e);
    }
  },
  /** @returns URL prefix of user images (append `{kind}/{name}`). */
  userImageBase: (): Promise<string> => call("user_image_base"),

  // history
  /** @param entry Progress. */
  historySave: (entry: WatchEntry): Promise<void> => call("history_save", { entry }),
  /** @param limit Max titles. @returns Latest entry per title. */
  historyRecent: (limit: number): Promise<WatchEntry[]> => call("history_recent", { limit }),
  /** @returns Every episode entry, newest first (statistics). */
  historyAll: (): Promise<WatchEntry[]> => call("history_all"),
  /** @param animeId Title. @returns Progress per episode. */
  historyTitle: (animeId: number): Promise<WatchEntry[]> => call("history_title", { animeId }),
  /** @param animeId Title to forget. */
  historyForget: (animeId: number): Promise<void> => call("history_forget", { animeId }),
  /**
   * Saves a PNG to `Pictures/AniLib`.
   * @param png PNG bytes.
   * @param name Base file name.
   * @returns Saved path.
   */
  screenshotSave: async (png: Uint8Array, name: string): Promise<string> => {
    try {
      return await invoke<string>("screenshot_save", png, { headers: { "x-name": encodeURIComponent(name) } });
    } catch (e) {
      throw toAppError(e);
    }
  },
} as const;
