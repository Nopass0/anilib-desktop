/**
 * Drives the GPU filter: renders every new video frame through {@link GlRenderer} while the
 * filter is active, measuring frame brightness twice a second for adaptive tone.
 * @module player/useGlFilter
 */
import { useEffect, useMemo, useState } from "react";
import { effectiveFilter, isNeutral, shaderParams } from "../lib/videoFilter";
import type { VideoFilter } from "../lib/types";
import { frameLuma, GlRenderer } from "./glRenderer";

/** Hook result. */
export interface GlFilterState {
  /** The canvas shows the graded picture (hide the raw video). */
  active: boolean;
  /** Night preset was applied automatically. */
  autoNight: boolean;
  /** WebGL2 is unavailable. */
  unsupported: boolean;
}

/** `requestVideoFrameCallback` (Chromium) typed locally. */
type RvfcVideo = HTMLVideoElement & { requestVideoFrameCallback?: (cb: () => void) => number; cancelVideoFrameCallback?: (id: number) => void };

/**
 * Runs the GPU filter.
 * @param video Video element.
 * @param canvas Output canvas laid over the video.
 * @param filter Saved filter settings.
 * @returns Render state.
 */
export function useGlFilter(video: HTMLVideoElement | null, canvas: HTMLCanvasElement | null, filter: VideoFilter): GlFilterState {
  const [minute, setMinute] = useState(() => Math.floor(Date.now() / 60_000));
  const [unsupported, setUnsupported] = useState(false);
  // Re-evaluate auto-night once a minute.
  useEffect(() => {
    const t = window.setInterval(() => setMinute(Math.floor(Date.now() / 60_000)), 60_000);
    return () => window.clearInterval(t);
  }, []);
  const eff = useMemo(() => effectiveFilter(filter, new Date(minute * 60_000)), [filter, minute]);
  const neutral = !eff.filter.enabled || isNeutral(shaderParams(eff.filter, 0.5));
  const active = !!video && !!canvas && !neutral && !unsupported;

  useEffect(() => {
    if (!active || !video || !canvas) return;
    const r = GlRenderer.create(canvas);
    if (!r) {
      setUnsupported(true);
      return;
    }
    const v = video as RvfcVideo;
    const probe = document.createElement("canvas");
    let luma = 0.5;
    let lastProbe = 0;
    let handle = 0;
    let alive = true;
    /** Renders one frame and schedules the next. */
    const frame = (): void => {
      if (!alive) return;
      const now = performance.now();
      if (now - lastProbe > 500) {
        lastProbe = now;
        // Smooth the measurement so the tone does not flicker between cuts.
        luma = luma * 0.6 + frameLuma(video, probe) * 0.4;
      }
      r.draw(video, shaderParams(eff.filter, luma));
      handle = v.requestVideoFrameCallback ? v.requestVideoFrameCallback(frame) : requestAnimationFrame(frame);
    };
    frame();
    // Redraw on seek, pause and initial frame load while paused.
    const onRedraw = (): void => r.draw(video, shaderParams(eff.filter, luma));
    video.addEventListener("seeked", onRedraw);
    video.addEventListener("pause", onRedraw);
    video.addEventListener("loadeddata", onRedraw);
    return () => {
      alive = false;
      video.removeEventListener("seeked", onRedraw);
      video.removeEventListener("pause", onRedraw);
      video.removeEventListener("loadeddata", onRedraw);
      if (v.cancelVideoFrameCallback) v.cancelVideoFrameCallback(handle);
      else cancelAnimationFrame(handle);
    };
  }, [active, video, canvas, eff.filter]);

  return { active, autoNight: eff.autoNight, unsupported };
}
