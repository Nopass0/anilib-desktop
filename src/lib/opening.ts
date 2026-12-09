/**
 * Opening auto-skip by frame fingerprints.
 *
 * A fingerprint is a 16×9 grayscale thumbnail (144 bytes) of a video frame, averaged from a 64×36
 * downscale so compression noise and quality differences do not matter. The user marks the opening
 * once; fingerprints of a few frames after its start are stored with the opening length. While another
 * episode plays, every sampled frame is compared to them — two reference frames voting for the same
 * opening start (or one very close match) trigger a jump to `start + length`.
 * @module lib/opening
 */

/** Fingerprint width. */
export const SIG_W = 16;
/** Fingerprint height. */
export const SIG_H = 9;
/** Bytes per fingerprint. */
export const SIG_LEN = SIG_W * SIG_H;
/** Offsets (seconds after the opening start) of the reference frames. */
export const REF_OFFSETS: readonly number[] = [0.6, 1.6, 3, 5, 8, 12, 17, 23];

/** Reference frame (mirrors Rust `OpeningFrame`). */
export interface OpeningFrame {
  dt: number;
  sig: number[];
}

/** Opening of a title (mirrors Rust `OpeningMark`). */
export interface OpeningMark {
  length: number;
  start: number;
  frames: OpeningFrame[];
  episodeId: number;
}

/**
 * Builds a fingerprint from RGBA pixels of a `(SIG_W·k)×(SIG_H·k)` image by block-averaging luma.
 * @param rgba Pixel data (length `w·h·4`).
 * @param w Source width (multiple of 16).
 * @param h Source height (multiple of 9).
 * @returns 144 luma values 0..255.
 */
export function signatureFromRgba(rgba: ArrayLike<number>, w: number, h: number): number[] {
  const bx = w / SIG_W;
  const by = h / SIG_H;
  const out = new Array<number>(SIG_LEN).fill(0);
  for (let y = 0; y < h; y++) {
    const row = Math.min(SIG_H - 1, Math.floor(y / by)) * SIG_W;
    for (let x = 0; x < w; x++) {
      const i = (y * w + x) * 4;
      const l = 0.299 * (rgba[i] ?? 0) + 0.587 * (rgba[i + 1] ?? 0) + 0.114 * (rgba[i + 2] ?? 0);
      const k = row + Math.min(SIG_W - 1, Math.floor(x / bx));
      out[k] = (out[k] ?? 0) + l;
    }
  }
  const n = bx * by;
  return out.map((v) => Math.round(v / n));
}

/**
 * Mean absolute difference of two fingerprints, after removing their average brightness (so a
 * slightly brighter encode still matches).
 * @param a Fingerprint.
 * @param b Fingerprint.
 * @returns 0 (identical) .. 255.
 */
export function sigDistance(a: readonly number[], b: readonly number[]): number {
  if (a.length !== b.length || !a.length) return 255;
  const ma = a.reduce((s, x) => s + x, 0) / a.length;
  const mb = b.reduce((s, x) => s + x, 0) / b.length;
  let d = 0;
  for (let i = 0; i < a.length; i++) d += Math.abs((a[i] ?? 0) - ma - ((b[i] ?? 0) - mb));
  return d / a.length;
}

/**
 * Contrast of a fingerprint (standard deviation). Flat frames (black, white, single colour) are
 * useless as references because they appear everywhere.
 * @param sig Fingerprint.
 */
export function sigContrast(sig: readonly number[]): number {
  if (!sig.length) return 0;
  const m = sig.reduce((s, x) => s + x, 0) / sig.length;
  return Math.sqrt(sig.reduce((s, x) => s + (x - m) ** 2, 0) / sig.length);
}

/** Minimum contrast of a usable reference frame. */
export const MIN_CONTRAST = 12;
/** Distance under which a frame counts as a match. */
export const MATCH_DIST = 9;
/** Distance under which a single match is trusted on its own. */
export const STRONG_DIST = 4;

/**
 * Keeps only distinctive reference frames: enough contrast and not near-duplicates of each other.
 * @param frames Candidates.
 * @returns Filtered frames (input order).
 */
export function distinctiveFrames(frames: readonly OpeningFrame[]): OpeningFrame[] {
  const out: OpeningFrame[] = [];
  for (const f of frames) {
    if (f.sig.length !== SIG_LEN || sigContrast(f.sig) < MIN_CONTRAST) continue;
    if (out.some((o) => sigDistance(o.sig, f.sig) < MATCH_DIST * 1.5)) continue;
    out.push(f);
  }
  return out;
}

/**
 * Stateful matcher fed with fingerprints of the playing episode.
 *
 * Each frame matching reference `i` votes for an opening start at `t − dt_i`. Two votes from different
 * reference frames within 0.7 s of each other, or a single vote with a very small distance when only
 * one reference exists, confirm the opening.
 */
export class OpeningDetector {
  private votes: { start: number; ref: number; at: number }[] = [];
  private done = false;

  /**
   * @param mark Opening of the title.
   */
  constructor(private readonly mark: OpeningMark) {}

  /** Whether the detector already fired for this episode. */
  get fired(): boolean {
    return this.done;
  }

  /** Forgets votes (call after the user seeks). */
  reset(): void {
    this.votes = [];
  }

  /**
   * Feeds one frame.
   * @param t Media time of the frame, seconds.
   * @param sig Its fingerprint.
   * @returns Time to jump to (end of the opening) when confirmed, else `null`.
   */
  feed(t: number, sig: readonly number[]): number | null {
    if (this.done) return null;
    const refs = this.mark.frames;
    this.votes = this.votes.filter((v) => t - v.at < 30);
    for (let i = 0; i < refs.length; i++) {
      const r = refs[i];
      if (!r) continue;
      const d = sigDistance(r.sig, sig);
      if (d > MATCH_DIST) continue;
      const start = t - r.dt;
      if (refs.length === 1 && d <= STRONG_DIST) return this.fire(start);
      if (this.votes.some((v) => v.ref !== i && Math.abs(v.start - start) < 0.7)) return this.fire(start);
      this.votes.push({ start, ref: i, at: t });
    }
    return null;
  }

  private fire(start: number): number {
    this.done = true;
    return Math.max(0, start) + this.mark.length;
  }
}

/** Reusable 64×36 canvas for sampling. */
let sampleCanvas: HTMLCanvasElement | null = null;

/**
 * Takes the fingerprint of the frame currently shown by a video.
 * @param video Video element (must be same-origin / CORS-enabled).
 * @returns Fingerprint, or `null` when the frame cannot be read.
 */
export function videoSignature(video: HTMLVideoElement): number[] | null {
  if (video.readyState < 2 || !video.videoWidth) return null;
  const w = SIG_W * 4;
  const h = SIG_H * 4;
  sampleCanvas ??= Object.assign(document.createElement("canvas"), { width: w, height: h });
  const ctx = sampleCanvas.getContext("2d", { willReadFrequently: true });
  if (!ctx) return null;
  try {
    ctx.drawImage(video, 0, 0, w, h);
    return signatureFromRgba(ctx.getImageData(0, 0, w, h).data, w, h);
  } catch {
    return null;
  }
}

/**
 * Captures reference fingerprints by seeking a hidden copy of the stream.
 * @param src Stream URL.
 * @param start Opening start, seconds.
 * @param length Opening length, seconds.
 * @returns Distinctive reference frames.
 */
export async function captureOpening(src: string, start: number, length: number): Promise<OpeningFrame[]> {
  const v = document.createElement("video");
  v.crossOrigin = "anonymous";
  v.muted = true;
  v.preload = "auto";
  v.src = src;
  await new Promise<void>((res, rej) => {
    v.onloadeddata = () => res();
    v.onerror = () => rej(new Error("не удалось открыть видео"));
  });
  const frames: OpeningFrame[] = [];
  try {
    for (const dt of REF_OFFSETS) {
      if (dt > length - 0.5) break;
      v.currentTime = start + dt;
      await new Promise<void>((res) => {
        const t = window.setTimeout(res, 4000);
        v.onseeked = () => {
          window.clearTimeout(t);
          res();
        };
      });
      const sig = videoSignature(v);
      if (sig) frames.push({ dt, sig });
    }
  } finally {
    v.removeAttribute("src");
    v.load();
  }
  return distinctiveFrames(frames);
}
