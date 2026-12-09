/**
 * Clip model and math: vertical (9:16) crop keyframes with eased interpolation, crop rectangle
 * computation, start/end transitions. Pure functions shared by the editor preview and the renderer.
 * @module clip
 */

/** Crop position at a moment of the episode. */
export interface CropKey {
  /** Episode time, seconds. */
  t: number;
  /** Horizontal centre of the crop, fraction of the source width (0..1). */
  x: number;
  /** Vertical centre (matters when zoomed), 0..1. */
  y: number;
  /** Zoom: 1 = crop height equals the source height. */
  zoom: number;
}

/** Static crop (used when there are no keyframes). */
export type Crop = Omit<CropKey, "t">;

/** Output aspect ratio (width / height) of vertical clips. */
export const VERTICAL = 9 / 16;
/** Longest allowed clip, seconds. */
export const MAX_CLIP_SECONDS = 180;
/** Transition kinds. */
export type Transition = "none" | "fade" | "zoom" | "blur" | "dip";

/**
 * Cubic ease in/out.
 * @param p Progress 0..1.
 */
export function easeInOut(p: number): number {
  const x = Math.min(1, Math.max(0, p));
  return x < 0.5 ? 4 * x * x * x : 1 - (-2 * x + 2) ** 3 / 2;
}

/**
 * Crop at time `t`: before the first / after the last key it holds; between keys it moves with
 * cubic easing (smooth camera pans instead of jumps).
 * @param keys Keyframes (any order).
 * @param t Time.
 * @param fallback Crop when there are no keys.
 */
export function cropAt(keys: readonly CropKey[], t: number, fallback: Crop): Crop {
  if (!keys.length) return fallback;
  const sorted = [...keys].sort((a, b) => a.t - b.t);
  const first = sorted[0] as CropKey;
  const last = sorted[sorted.length - 1] as CropKey;
  if (t <= first.t) return { x: first.x, y: first.y, zoom: first.zoom };
  if (t >= last.t) return { x: last.x, y: last.y, zoom: last.zoom };
  for (let i = 0; i < sorted.length - 1; i++) {
    const a = sorted[i] as CropKey;
    const b = sorted[i + 1] as CropKey;
    if (t >= a.t && t <= b.t) {
      const p = easeInOut((t - a.t) / Math.max(1e-6, b.t - a.t));
      return { x: a.x + (b.x - a.x) * p, y: a.y + (b.y - a.y) * p, zoom: a.zoom + (b.zoom - a.zoom) * p };
    }
  }
  return { x: last.x, y: last.y, zoom: last.zoom };
}

/** Pixel rectangle. */
export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/**
 * Source rectangle for a crop, clamped inside the frame.
 * @param srcW Source width.
 * @param srcH Source height.
 * @param crop Crop.
 * @param aspect Output aspect (w/h).
 */
export function cropRect(srcW: number, srcH: number, crop: Crop, aspect = VERTICAL): Rect {
  const zoom = Math.min(4, Math.max(1, crop.zoom));
  let h = srcH / zoom;
  let w = h * aspect;
  if (w > srcW) {
    w = srcW;
    h = w / aspect;
  }
  const x = Math.min(srcW - w, Math.max(0, crop.x * srcW - w / 2));
  const y = Math.min(srcH - h, Math.max(0, crop.y * srcH - h / 2));
  return { x, y, w, h };
}

/**
 * Inverse of {@link cropRect}: crop centre for a rectangle's left edge (used while dragging).
 * @param left Left edge in source pixels.
 * @param w Rect width.
 * @param srcW Source width.
 */
export function centerFromLeft(left: number, w: number, srcW: number): number {
  return Math.min(1, Math.max(0, (left + w / 2) / srcW));
}

/** Visual effect values of a transition at a moment. */
export interface TransitionState {
  /** Opacity of the picture (black behind). */
  alpha: number;
  /** Extra zoom factor. */
  scale: number;
  /** Blur in px (relative to 1080 px height). */
  blur: number;
}

/**
 * Start/end transition state.
 * @param kind Transition.
 * @param t Episode time.
 * @param start Clip start.
 * @param end Clip end.
 * @param dur Transition length in seconds.
 * @param edges Which edges animate (montage fragments only fade the outer edges of the whole clip).
 */
export function transitionAt(kind: Transition | string, t: number, start: number, end: number, dur = 0.45, edges: { in: boolean; out: boolean } = { in: true, out: true }): TransitionState {
  if (kind === "none" || (!edges.in && !edges.out)) return { alpha: 1, scale: 1, blur: 0 };
  const fromStart = edges.in ? t - start : Infinity;
  const toEnd = edges.out ? end - t : Infinity;
  const edge = Math.min(1, Math.max(0, Math.min(fromStart, toEnd) / dur));
  const e = easeInOut(edge);
  switch (kind) {
    case "zoom":
      return { alpha: 0.4 + 0.6 * e, scale: 1 + (1 - e) * 0.18, blur: 0 };
    case "blur":
      return { alpha: 0.5 + 0.5 * e, scale: 1, blur: (1 - e) * 24 };
    default:
      return { alpha: e, scale: 1, blur: 0 };
  }
}

/**
 * Normalises a range: ordered, inside the duration, at most {@link MAX_CLIP_SECONDS}, at least 1 s.
 * @param a One end.
 * @param b Other end.
 * @param duration Episode duration.
 * @returns `[start, end]`.
 */
export function normalizeRange(a: number, b: number, duration: number): [number, number] {
  let s = Math.max(0, Math.min(a, b));
  let e = Math.min(duration || Infinity, Math.max(a, b));
  if (e - s > MAX_CLIP_SECONDS) e = s + MAX_CLIP_SECONDS;
  if (e - s < 1) {
    e = Math.min(duration || s + 1, s + 1);
    s = Math.max(0, e - 1);
  }
  return [s, e];
}

/**
 * Inserts or replaces the keyframe closest to `t` (within `snap` seconds).
 * @param keys Keys.
 * @param key New key.
 * @param snap Snap distance.
 */
export function upsertKey(keys: readonly CropKey[], key: CropKey, snap = 0.3): CropKey[] {
  const i = keys.findIndex((k) => Math.abs(k.t - key.t) <= snap);
  const next = i >= 0 ? keys.map((k, j) => (j === i ? { ...key, t: k.t } : k)) : [...keys, key];
  return next.sort((a, b) => a.t - b.t);
}

/** Output resolutions offered in the editor. */
export const CLIP_SIZES: ReadonlyArray<{ height: number; label: string }> = [
  { height: 1280, label: "720 × 1280" },
  { height: 1920, label: "1080 × 1920" },
  { height: 2560, label: "1440 × 2560" },
];

/**
 * Output size for a height, even numbers.
 * @param height Output height.
 */
export function outputSize(height: number): { width: number; height: number } {
  const h = Math.round(height / 2) * 2;
  return { width: Math.round((h * VERTICAL) / 2) * 2, height: h };
}

/** One fragment of a montage. */
export interface ClipSegment {
  /** Stable id for React keys. */
  id: number;
  start: number;
  end: number;
  keys: CropKey[];
  crop: Crop;
  /** Transition from the previous fragment into this one (ignored for the first). */
  join: Transition;
  /** Episode the fragment is cut from (montage across episodes); absent = current episode. */
  episodeId?: number;
  /** Episode number for labels. */
  episodeNumber?: string;
  /** Stream URL for rendering (filled in right before export). */
  src?: string;
  /** Subtitles of that episode to burn in (snapshot taken when the fragment was created). */
  cues?: readonly import("./subtitles").Cue[];
}

/** Length of a join between fragments, seconds. */
export const JOIN_SECONDS = 0.5;

/**
 * Total length of a montage.
 * @param segs Fragments.
 */
export function montageLength(segs: readonly Pick<ClipSegment, "start" | "end">[]): number {
  return segs.reduce((s, x) => s + Math.max(0, x.end - x.start), 0);
}

/**
 * Moves a fragment one place left or right.
 * @param segs Fragments.
 * @param i Index.
 * @param dir −1 or +1.
 * @returns New array (unchanged when out of bounds).
 */
export function moveSegment<T>(segs: readonly T[], i: number, dir: -1 | 1): T[] {
  const j = i + dir;
  if (i < 0 || j < 0 || i >= segs.length || j >= segs.length) return [...segs];
  const out = [...segs];
  [out[i], out[j]] = [out[j] as T, out[i] as T];
  return out;
}

/** How the previous fragment's frozen last frame is drawn over the new one during a join. */
export interface JoinState {
  /** Opacity of the previous frame (0 = gone). */
  prevAlpha: number;
  /** Extra zoom of the new picture. */
  scale: number;
  /** Blur (px at 1080 p) applied to the previous frame. */
  blur: number;
  /** Black overlay opacity (dip to black). */
  black: number;
}

/**
 * Join state `tt` seconds into a fragment.
 * @param kind Join transition.
 * @param tt Seconds since the fragment start.
 * @param dur Join length.
 */
export function joinAt(kind: Transition | string, tt: number, dur = JOIN_SECONDS): JoinState {
  if (kind === "none" || tt >= dur) return { prevAlpha: 0, scale: 1, blur: 0, black: 0 };
  const p = easeInOut(Math.max(0, tt) / dur);
  switch (kind) {
    case "zoom":
      return { prevAlpha: 1 - p, scale: 1 + (1 - p) * 0.12, blur: 0, black: 0 };
    case "blur":
      return { prevAlpha: 1 - p, scale: 1, blur: (1 - p) * 18, black: 0 };
    case "dip":
      // First half: previous frame fades to black; second half: black lifts off the new picture.
      return p < 0.5 ? { prevAlpha: 1, scale: 1, blur: 0, black: p * 2 } : { prevAlpha: 0, scale: 1, blur: 0, black: (1 - p) * 2 };
    default:
      return { prevAlpha: 1 - p, scale: 1, blur: 0, black: 0 };
  }
}
