/**
 * Filmstrip thumbnails for timelines: frames at evenly spaced times of a time window, grabbed from a
 * (light, low-resolution) stream by a hidden video element that seeks from one time to the next.
 * Frames are cached per stream and time (rounded to 0.25 s), so re-centring a window or reopening the
 * editor reuses what was already decoded.
 * @module player/useFilmstrip
 */
import { useEffect, useState } from "react";

/** One thumbnail. */
export interface FilmFrame {
  /** Episode time, seconds. */
  t: number;
  /** JPEG data URL (empty while loading). */
  url: string;
}

/** `src|t` → data URL. */
const cache = new Map<string, string>();
/** Thumbnail height in px (width follows the video aspect). */
const THUMB_H = 54;

/**
 * Times of `count` frames centred in equal slices of `[from, to]`.
 * @param from Window start.
 * @param to Window end.
 * @param count Number of frames.
 * @returns Times rounded to 0.25 s.
 */
export function filmTimes(from: number, to: number, count: number): number[] {
  if (!(to > from) || count < 1) return [];
  const step = (to - from) / count;
  return Array.from({ length: count }, (_, i) => Math.round((from + step * (i + 0.5)) * 4) / 4);
}

/**
 * Filmstrip hook.
 * @param src Stream URL (CORS-clean); `null` disables.
 * @param from Window start, seconds.
 * @param to Window end, seconds.
 * @param count Frames to show.
 * @returns Frames in time order (urls fill in as they are decoded).
 */
export function useFilmstrip(src: string | null | undefined, from: number, to: number, count: number): FilmFrame[] {
  const key = `${src ?? ""}|${from.toFixed(2)}|${to.toFixed(2)}|${count}`;
  const [frames, setFrames] = useState<FilmFrame[]>([]);

  useEffect(() => {
    const times = filmTimes(from, to, count);
    if (!src || !times.length) {
      setFrames([]);
      return;
    }
    const current = times.map((t) => ({ t, url: cache.get(`${src}|${t}`) ?? "" }));
    setFrames(current);
    const missing = current.filter((f) => !f.url);
    if (!missing.length) return;

    let alive = true;
    const v = document.createElement("video");
    v.crossOrigin = "anonymous";
    v.muted = true;
    v.preload = "auto";
    const canvas = document.createElement("canvas");
    const ctx = canvas.getContext("2d");
    /** Seeks to `t` and resolves after the frame is ready (or a timeout). */
    const seek = (t: number): Promise<void> =>
      new Promise((res) => {
        const to = window.setTimeout(res, 2500);
        v.onseeked = () => {
          window.clearTimeout(to);
          res();
        };
        v.currentTime = t;
      });
    const run = async (): Promise<void> => {
      // The source is set only after the debounce, with handlers attached first (no missed event).
      await new Promise<void>((res) => {
        v.onloadedmetadata = () => res();
        v.onerror = () => res();
        v.src = src;
      });
      if (!v.videoWidth || !ctx) return;
      canvas.height = THUMB_H;
      canvas.width = Math.round((THUMB_H * v.videoWidth) / v.videoHeight);
      for (const f of missing) {
        if (!alive) return;
        await seek(f.t);
        if (!alive) return;
        try {
          ctx.drawImage(v, 0, 0, canvas.width, canvas.height);
          const url = canvas.toDataURL("image/jpeg", 0.6);
          cache.set(`${src}|${f.t}`, url);
          setFrames((prev) => prev.map((x) => (x.t === f.t ? { ...x, url } : x)));
        } catch {
          return;
        }
      }
    };
    // Small delay so rapid window changes (dragging) do not start a decode each time.
    const timer = window.setTimeout(() => void run(), 180);
    return () => {
      alive = false;
      window.clearTimeout(timer);
      v.removeAttribute("src");
      v.load();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `key` captures all inputs
  }, [key]);

  return frames;
}
