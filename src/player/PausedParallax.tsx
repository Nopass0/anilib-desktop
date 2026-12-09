/**
 * Live 3D Multi-Layer Parallax Overlay for paused video episodes (`VideoPlayer`).
 *
 * Key safety guarantees:
 * 1. Always captures pixels directly from `HTMLVideoElement` (`video`) — NEVER from WebGL canvases
 *    (`glCanvas` / `sakugaCanvas`) whose `preserveDrawingBuffer: false` backbuffers clear to black
 *    after presentation (e.g. during Auto-Night filter at night or Sakuga playback)!
 * 2. Verifies that captured frame pixels are non-empty (`alpha > 0`) and only reveals `.is-ready`
 *    (`opacity: 1`) AFTER `renderParallaxFrame` has actually painted a valid 3D frame (`ok === true`).
 * 3. While playing or seeking, renders nothing (`0%` CPU / GPU overhead) and hides in `0 ms` on Play.
 *
 * @module player/PausedParallax
 */
import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  registerParallaxTarget,
  releaseParallaxGpuKey,
  renderParallaxFrame,
  requestPausedFramePack,
  type DepthRecord,
} from "../lib/parallax";
import { useOptionalSettings } from "../state/settings";

export interface PausedParallaxProps {
  /** Active `<video>` element (CORS-clean local media proxy stream). */
  video: HTMLVideoElement | null;
  /** Whether the video is currently playing. */
  playing: boolean;
  /** Whether the player is buffering. */
  waiting: boolean;
}

const SNAP_MAX_W = 640;

/** Verifies that `canvas` actually received decoded video pixels (not a cleared transparent/empty buffer). */
function hasDecodedPixels(ctx: CanvasRenderingContext2D, w: number, h: number): boolean {
  try {
    const sw = Math.min(16, w);
    const sh = Math.min(9, h);
    const ox = Math.max(0, Math.floor((w - sw) / 2));
    const oy = Math.max(0, Math.floor((h - sh) / 2));
    const data = ctx.getImageData(ox, oy, sw, sh).data;
    for (let i = 3; i < data.length; i += 4) {
      if ((data[i] ?? 0) > 0) return true;
    }
    return false;
  } catch {
    return false;
  }
}

export function PausedParallax({
  video,
  playing,
  waiting,
}: PausedParallaxProps): ReactNode {
  const settings = useOptionalSettings();
  const p = settings.parallax;
  const enabled = p.enabled && p.pausedVideo && p.useDepth && !settings.reduceMotion && settings.animations !== "none";
  const shouldActivate = enabled && !playing && !waiting && !!video;

  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const [readyKey, setReadyKey] = useState<string | null>(null);
  const [painted, setPainted] = useState(false);
  const frameSourceRef = useRef<HTMLCanvasElement | null>(null);
  const depthRef = useRef<DepthRecord | null>(null);
  const [seekTick, setSeekTick] = useState(0);

  // Hide immediately on seek while paused, then re-capture after seek settles.
  useEffect(() => {
    if (!video || !shouldActivate) return;
    const onSeeking = (): void => {
      setPainted(false);
      setReadyKey(null);
    };
    const onSeeked = (): void => setSeekTick((n) => n + 1);
    video.addEventListener("seeking", onSeeking);
    video.addEventListener("seeked", onSeeked);
    return () => {
      video.removeEventListener("seeking", onSeeking);
      video.removeEventListener("seeked", onSeeked);
    };
  }, [video, shouldActivate]);

  // Capture paused frame directly from `<video>` after 150 ms debounce and compute 3D pack.
  useEffect(() => {
    if (!shouldActivate || !video) {
      setPainted(false);
      setReadyKey(null);
      return;
    }

    let cancelled = false;
    let allocatedKey: string | null = null;

    const timer = window.setTimeout(() => {
      void (async () => {
        if (cancelled || !video || video.readyState < 2 || video.videoWidth < 16 || video.videoHeight < 16) return;

        const vw = video.videoWidth;
        const vh = video.videoHeight;

        // 1. Capture crisp frame directly from `video` (NEVER from preserveDrawingBuffer=false WebGL canvas!).
        const scaleFull = Math.min(1, 1920 / Math.max(vw, vh));
        const fullW = Math.max(2, Math.round(vw * scaleFull));
        const fullH = Math.max(2, Math.round(vh * scaleFull));
        const fullCanvas = document.createElement("canvas");
        fullCanvas.width = fullW;
        fullCanvas.height = fullH;
        const fullCtx = fullCanvas.getContext("2d");
        if (!fullCtx) return;
        try {
          if (vw > 64 && vh > 64) {
            fullCtx.drawImage(video, 2, 2, vw - 4, vh - 4, 0, 0, fullW, fullH);
          } else {
            fullCtx.drawImage(video, 0, 0, fullW, fullH);
          }
        } catch {
          return;
        }

        // 2. Compact 640px JPEG snapshot for fast neural 3D geometry on backend.
        const scaleSnap = Math.min(1, SNAP_MAX_W / Math.max(vw, vh));
        const snapW = Math.max(16, Math.round(vw * scaleSnap));
        const snapH = Math.max(16, Math.round(vh * scaleSnap));
        const snapCanvas = document.createElement("canvas");
        snapCanvas.width = snapW;
        snapCanvas.height = snapH;
        const snapCtx = snapCanvas.getContext("2d", { willReadFrequently: true });
        if (!snapCtx) return;
        snapCtx.drawImage(fullCanvas, 0, 0, snapW, snapH);

        if (!hasDecodedPixels(snapCtx, snapW, snapH)) return;

        const blob = await new Promise<Blob | null>((r) => snapCanvas.toBlob(r, "image/jpeg", 0.85));
        if (!blob || cancelled) return;

        const rec = await requestPausedFramePack(new Uint8Array(await blob.arrayBuffer()), p.preferGpu);
        if (!rec || cancelled) return;

        allocatedKey = `paused:${Math.round(video.currentTime * 24)}:${rec.version}`;
        frameSourceRef.current = fullCanvas;
        depthRef.current = rec;
        setPainted(false);
        setReadyKey(allocatedKey);
      })();
    }, 150);

    return () => {
      cancelled = true;
      window.clearTimeout(timer);
      if (allocatedKey) releaseParallaxGpuKey(allocatedKey);
    };
  }, [shouldActivate, video, p.preferGpu, seekTick]);

  // Drive paused 3D scene from global cursor movement via `ParallaxDirector`; reveal ONLY after first valid paint!
  useEffect(() => {
    const canvas = canvasRef.current;
    const fullFrame = frameSourceRef.current;
    const depth = depthRef.current;
    if (!readyKey || !shouldActivate || !canvas || !fullFrame || !depth) return;

    canvas.width = fullFrame.width;
    canvas.height = fullFrame.height;

    let revealed = false;
    const container = canvas.parentElement ?? canvas;
    const effTension = p.autoEffects ? (p.tension ?? 0.55) * 0.45 + depth.tensionScale * 0.55 : (p.tension ?? 0.55);

    const handle = registerParallaxTarget(
      container,
      true,
      (px, py, engage) => {
        const ok = renderParallaxFrame({
          key: readyKey,
          target: canvas,
          colorImg: fullFrame,
          colorWidth: fullFrame.width,
          colorHeight: fullFrame.height,
          depth,
          pointerX: px * 0.72,
          pointerY: py * 0.72,
          engage,
          shiftPx: p.shift * 0.85,
          intensity: p.intensity,
          sharpen: p.upscale,
          fit: "contain",
          mode: p.renderMode,
          tension: effTension,
          autoEffects: p.autoEffects,
        });
        if (ok && !revealed) {
          revealed = true;
          setPainted(true);
        }
      },
      effTension,
      p.autoMotion ?? true,
    );

    const ro =
      typeof ResizeObserver !== "undefined"
        ? new ResizeObserver(() => {
            handle.markRectDirty();
          })
        : null;
    ro?.observe(container);

    return () => {
      handle.dispose();
      ro?.disconnect();
    };
  }, [readyKey, shouldActivate, p.shift, p.intensity, p.upscale, p.renderMode, p.tension, p.autoEffects, p.autoMotion]);

  if (!shouldActivate) return null;

  return <canvas ref={canvasRef} className={`p-paused-parallax${readyKey && painted ? " is-ready" : ""}`} aria-hidden />;
}
