/**
 * Seek bar with three layers: chunks cached on disk by the Rust proxy, the browser buffer and the
 * played part; hover tooltip with time; pointer drag scrubbing.
 * @module player/SeekBar
 */
import { useEffect, useRef, useState, type PointerEvent, type ReactNode } from "react";
import { formatTime } from "../lib/format";

/** Props. */
export interface SeekBarProps {
  /** Current time, s. */
  current: number;
  /** Duration, s. */
  duration: number;
  /** Browser-buffered ranges in seconds. */
  buffered: ReadonlyArray<readonly [number, number]>;
  /** Proxy-cached spans as fractions 0..1. */
  cached: ReadonlyArray<readonly [number, number]>;
  /** Called with the target time while/after dragging. */
  onSeek: (t: number) => void;
  /** Checkpoint times in seconds (drawn as ticks). */
  markers?: readonly number[];
  /** Light (no read-ahead) low-quality stream used for frame previews; `null` disables them. */
  previewSrc?: string | null;
}

/**
 * Frame preview for the seek tooltip: a hidden video element seeks to the hovered time (throttled,
 * one seek in flight at a time) and the decoded frame is drawn into a small canvas.
 * @param src Preview stream URL.
 * @param time Hovered time in seconds (`null` when not hovering).
 * @returns Ref for the preview canvas and whether a frame is shown.
 */
function useFramePreview(src: string | null | undefined, time: number | null): [React.RefObject<HTMLCanvasElement | null>, boolean] {
  const canvas = useRef<HTMLCanvasElement | null>(null);
  const video = useRef<HTMLVideoElement | null>(null);
  const busy = useRef(false);
  const wanted = useRef<number | null>(null);
  const [ready, setReady] = useState(false);

  useEffect(() => {
    if (!src) return;
    const v = document.createElement("video");
    v.crossOrigin = "anonymous";
    v.muted = true;
    v.preload = "metadata";
    v.src = src;
    video.current = v;
    /** Draws the decoded frame and continues with the latest wanted time. */
    const onSeeked = (): void => {
      const c = canvas.current;
      const ctx = c?.getContext("2d");
      if (c && ctx && v.videoWidth) {
        ctx.drawImage(v, 0, 0, c.width, c.height);
        setReady(true);
      }
      busy.current = false;
      const next = wanted.current;
      if (next !== null && Math.abs(next - v.currentTime) > 0.5) {
        busy.current = true;
        v.currentTime = next;
      }
    };
    v.addEventListener("seeked", onSeeked);
    return () => {
      v.removeEventListener("seeked", onSeeked);
      v.removeAttribute("src");
      v.load();
      video.current = null;
    };
  }, [src]);

  useEffect(() => {
    wanted.current = time;
    const v = video.current;
    if (time === null) {
      setReady(false);
      return;
    }
    if (!v || busy.current || v.readyState < 1) return;
    busy.current = true;
    v.currentTime = time;
  }, [time]);

  return [canvas, ready];
}

/**
 * Converts a pointer X into a fraction of the element width.
 * @param clientX Pointer X.
 * @param rect Element rectangle.
 * @returns Fraction clamped to 0..1.
 */
export function fractionAt(clientX: number, rect: Pick<DOMRect, "left" | "width">): number {
  if (rect.width <= 0) return 0;
  return Math.min(1, Math.max(0, (clientX - rect.left) / rect.width));
}

/**
 * Seek bar component.
 * @param props Component props.
 */
export function SeekBar({ current, duration, buffered, cached, onSeek, markers = [], previewSrc = null }: SeekBarProps): ReactNode {
  const ref = useRef<HTMLDivElement | null>(null);
  const [hover, setHover] = useState<number | null>(null);
  const [drag, setDrag] = useState<number | null>(null);
  const dur = duration > 0 ? duration : 0;
  const played = drag ?? (dur ? current / dur : 0);
  const focus = drag ?? hover;
  // Quantise to 2 s steps so tiny mouse moves do not trigger new seeks.
  const previewTime = focus !== null && dur > 0 && previewSrc ? Math.round((focus * dur) / 2) * 2 : null;
  const [previewCanvas, previewReady] = useFramePreview(previewSrc, previewTime);

  /** Fraction under the pointer. */
  const at = (e: PointerEvent<HTMLDivElement>): number => (ref.current ? fractionAt(e.clientX, ref.current.getBoundingClientRect()) : 0);

  return (
    <div
      ref={ref}
      className={`seek ${drag !== null ? "dragging" : ""}`}
      role="slider"
      aria-label="Перемотка"
      aria-valuemin={0}
      aria-valuemax={Math.round(dur)}
      aria-valuenow={Math.round(current)}
      aria-valuetext={formatTime(current)}
      tabIndex={-1}
      onPointerDown={(e) => {
        e.currentTarget.setPointerCapture(e.pointerId);
        setDrag(at(e));
      }}
      onPointerMove={(e) => {
        const f = at(e);
        setHover(f);
        if (drag !== null) setDrag(f);
      }}
      onPointerUp={(e) => {
        const f = at(e);
        setDrag(null);
        if (dur) onSeek(f * dur);
      }}
      onPointerLeave={() => setHover(null)}
    >
      <div className="seek-track">
        {cached.map(([a, b], i) => (
          <div key={`c${i}`} className="seek-cached" style={{ left: `${a * 100}%`, width: `${(b - a) * 100}%` }} />
        ))}
        {dur > 0 &&
          buffered.map(([a, b], i) => <div key={`b${i}`} className="seek-buffered" style={{ left: `${(a / dur) * 100}%`, width: `${((b - a) / dur) * 100}%` }} />)}
        <div className="seek-played" style={{ width: `${played * 100}%` }} />
        {dur > 0 && markers.map((m, i) => <div key={`m${i}`} className="seek-marker" style={{ left: `${(m / dur) * 100}%` }} title={formatTime(m)} />)}
        <div className="seek-thumb" style={{ left: `${played * 100}%` }} />
      </div>
      {focus !== null && dur > 0 && (
        <div className={`seek-tip ${previewSrc ? "with-preview" : ""}`} style={{ left: `clamp(100px, ${focus * 100}%, calc(100% - 100px))` }}>
          {previewSrc && <canvas ref={previewCanvas} width={192} height={108} className={`seek-preview ${previewReady ? "ready" : ""}`} />}
          <span>{formatTime(focus * dur)}</span>
        </div>
      )}
    </div>
  );
}
