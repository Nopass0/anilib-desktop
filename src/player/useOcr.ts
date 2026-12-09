/**
 * Realtime OCR loop for a `<video>` element.
 *
 * Every `intervalMs` the current frame is drawn (downscaled) to an offscreen canvas and the raw
 * RGBA bytes are sent to Rust (`ocr_frame`, binary IPC). Rust skips unchanged frames, so a static
 * scene costs almost nothing. New texts are translated with the local model in one batch per
 * language and memoised here, so captions appear instantly when a sign reappears.
 *
 * Look-ahead: a hidden copy of the video walks 0.5–6 s ahead of playback, recognising (and
 * translating) those frames in advance. Rust caches results by frame fingerprint, so when playback
 * reaches such a frame the live request is answered from the cache with the translation ready.
 * @module player/useOcr
 */
import { useEffect, useRef, useState } from "react";
import { ipc, toAppError } from "../lib/ipc";
import { captureSize } from "../lib/ocrLayout";
import type { OcrBlock, OcrLang } from "../lib/types";

/** Options. */
export interface OcrOptions {
  enabled: boolean;
  intervalMs: number;
  maxWidth: number;
  translate: boolean;
  /** Pre-recognise upcoming frames on a hidden copy of the video. */
  lookAhead?: boolean;
}

/** Look-ahead window: how far ahead of playback frames are pre-recognised, seconds. */
export const AHEAD_MAX = 6;
/** Step between pre-recognised frames, seconds. */
export const AHEAD_STEP = 0.5;

/**
 * Next look-ahead position.
 * @param cursor Last pre-recognised time (or −∞).
 * @param now Playback position.
 * @returns Time to scan next, or `null` when the window is already covered.
 */
export function nextAheadTime(cursor: number, now: number): number | null {
  const from = Math.max(cursor + AHEAD_STEP, now + AHEAD_STEP);
  // Cursor fell behind (seek forward) or is far ahead (seek back): restart right after `now`.
  const t = cursor < now || cursor > now + AHEAD_MAX + 1 ? now + AHEAD_STEP : from;
  return t <= now + AHEAD_MAX ? t : null;
}

/** Hook state. */
export interface OcrState {
  /** Blocks of the last processed frame. */
  blocks: OcrBlock[];
  /** `lang|text` → translation. */
  translations: ReadonlyMap<string, string>;
  /** Last OCR time in ms. */
  elapsedMs: number;
  /** OCR error (loop stops). */
  error: string | null;
  /** Translation error (OCR continues). */
  translateError: string | null;
}

/**
 * Key of a block in the translation map.
 * @param b Block.
 */
export function blockKey(b: Pick<OcrBlock, "lang" | "text">): string {
  return `${b.lang}|${b.text}`;
}

/**
 * Captures the current frame as RGBA.
 * @param video Video element (must be CORS-clean).
 * @param canvas Reusable canvas.
 * @param maxWidth Max width.
 * @returns Pixels and size, or `null` when no frame is available.
 */
export function captureFrame(video: HTMLVideoElement, canvas: HTMLCanvasElement, maxWidth: number): { rgba: Uint8Array; width: number; height: number } | null {
  const { width, height } = captureSize(video.videoWidth, video.videoHeight, maxWidth);
  if (!width || !height || video.readyState < 2) return null;
  if (canvas.width !== width) canvas.width = width;
  if (canvas.height !== height) canvas.height = height;
  const ctx = canvas.getContext("2d", { willReadFrequently: true });
  if (!ctx) return null;
  ctx.drawImage(video, 0, 0, width, height);
  const img = ctx.getImageData(0, 0, width, height);
  return { rgba: new Uint8Array(img.data.buffer, img.data.byteOffset, img.data.byteLength), width, height };
}

/**
 * Runs the OCR loop.
 * @param video Video element (or `null`).
 * @param opts Options.
 * @returns Current OCR state.
 */
export function useOcr(video: HTMLVideoElement | null, opts: OcrOptions): OcrState {
  const [blocks, setBlocks] = useState<OcrBlock[]>([]);
  const [translations, setTranslations] = useState<Map<string, string>>(new Map());
  const [elapsedMs, setElapsed] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [translateError, setTranslateError] = useState<string | null>(null);
  const memo = useRef(new Map<string, string>());
  const pending = useRef(new Set<string>());

  useEffect(() => {
    if (!opts.enabled || !video) {
      setBlocks([]);
      return;
    }
    setError(null);
    let alive = true;
    let timer = 0;
    const canvas = document.createElement("canvas");
    void ipc.ocrReset().catch(() => undefined);

    /** Translates unseen texts, grouped by language. */
    const translateNew = async (bs: OcrBlock[]): Promise<void> => {
      const byLang = new Map<OcrLang, string[]>();
      for (const b of bs) {
        const k = blockKey(b);
        if (memo.current.has(k) || pending.current.has(k)) continue;
        pending.current.add(k);
        byLang.set(b.lang, [...(byLang.get(b.lang) ?? []), b.text]);
      }
      for (const [lang, texts] of byLang) {
        try {
          const out = await ipc.translate(texts, lang);
          texts.forEach((t, i) => memo.current.set(`${lang}|${t}`, out[i] ?? ""));
          setTranslateError(null);
        } catch (e) {
          setTranslateError(toAppError(e).message);
        } finally {
          texts.forEach((t) => pending.current.delete(`${lang}|${t}`));
        }
        if (alive) setTranslations(new Map(memo.current));
      }
    };

    /** One OCR tick; reschedules itself. */
    const tick = async (): Promise<void> => {
      if (!alive) return;
      try {
        const frame = captureFrame(video, canvas, opts.maxWidth);
        if (frame) {
          const r = await ipc.ocrFrame(frame.rgba, frame.width, frame.height);
          if (!alive) return;
          setElapsed(r.elapsedMs);
          if (!r.unchanged) {
            setBlocks(r.blocks);
            if (opts.translate && r.blocks.length) void translateNew(r.blocks);
          }
        }
      } catch (e) {
        const err = toAppError(e);
        // A tainted canvas or a missing recogniser will not fix itself: stop and report.
        setError(err.message);
        return;
      }
      if (alive) timer = window.setTimeout(() => void tick(), opts.intervalMs);
    };
    void tick();

    // Look-ahead loop on a hidden copy of the stream.
    let aheadTimer = 0;
    let ghost: HTMLVideoElement | null = null;
    if (opts.lookAhead !== false && video.currentSrc) {
      const g = document.createElement("video");
      ghost = g;
      g.crossOrigin = "anonymous";
      g.muted = true;
      g.preload = "auto";
      g.src = video.currentSrc;
      const aheadCanvas = document.createElement("canvas");
      let cursor = -Infinity;
      /** Seeks the ghost to the next upcoming time, recognises and translates it. */
      const ahead = async (): Promise<void> => {
        if (!alive) return;
        const t = video.paused ? null : nextAheadTime(cursor, video.currentTime);
        if (t !== null && g.readyState >= 1) {
          cursor = t;
          g.currentTime = t;
          await new Promise<void>((res) => {
            const to = window.setTimeout(res, 1500);
            g.onseeked = () => {
              window.clearTimeout(to);
              res();
            };
          });
          try {
            const frame = alive ? captureFrame(g, aheadCanvas, opts.maxWidth) : null;
            if (frame) {
              const r = await ipc.ocrFrame(frame.rgba, frame.width, frame.height, false, true);
              if (alive && opts.translate && r.blocks.length) void translateNew(r.blocks);
            }
          } catch {
            /* look-ahead is best effort */
          }
        }
        if (alive) aheadTimer = window.setTimeout(() => void ahead(), t === null ? 250 : 60);
      };
      aheadTimer = window.setTimeout(() => void ahead(), 400);
    }
    return () => {
      alive = false;
      window.clearTimeout(timer);
      window.clearTimeout(aheadTimer);
      if (ghost) {
        ghost.removeAttribute("src");
        ghost.load();
      }
    };
  }, [video, opts.enabled, opts.intervalMs, opts.maxWidth, opts.translate, opts.lookAhead]);

  return { blocks, translations, elapsedMs, error, translateError };
}
