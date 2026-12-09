/**
 * Animated "silk" background: luminous strand ribbons pour out from under the title bar, flow down
 * while spreading and dissolve. Rendered on a DPR-aware canvas with additive blending, capped at
 * ~40 fps, paused when hidden or while a video plays (a frozen frame stays visible).
 * @module components/WaveBackground
 */
import { useEffect, useRef, type ReactNode } from "react";
import { bandProgress, envelope, makeBands, rgba, sampleStrand, strandAlpha } from "../lib/waves";
import type { Theme } from "../lib/types";

/** Props. */
export interface WaveBackgroundProps {
  theme: Theme;
  /** 0..1. */
  intensity: number;
  /** Freeze the animation. */
  paused?: boolean;
  /** Disable completely. */
  enabled?: boolean;
}

/**
 * Renders the canvas.
 * @param props Component props.
 */
export function WaveBackground({ theme, intensity, paused = false, enabled = true }: WaveBackgroundProps): ReactNode {
  const ref = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    const canvas = ref.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx || !enabled) return;
    const bands = makeBands(theme, intensity);
    const dpr = Math.min(window.devicePixelRatio || 1, 1.5);
    const top = 44 * dpr;
    let raf = 0;
    let last = 0;
    const t0 = performance.now() - 14_000; // start mid-flow so the first frame is not empty

    /** Matches the backing store to the viewport. */
    const resize = (): void => {
      canvas.width = Math.max(1, Math.floor(window.innerWidth * dpr));
      canvas.height = Math.max(1, Math.floor(window.innerHeight * dpr));
    };

    /** Draws one frame at time `t` (s). */
    const draw = (t: number): void => {
      const w = canvas.width;
      const h = canvas.height;
      ctx.clearRect(0, 0, w, h);
      ctx.globalCompositeOperation = "lighter";
      ctx.lineCap = "round";
      for (const band of bands) {
        const p = bandProgress(band, t);
        const env = envelope(p);
        if (env <= 0.01) continue;
        const grad = ctx.createLinearGradient(0, 0, w, 0);
        // Soft glow ribbon under the strands.
        const mid = sampleStrand(band, Math.floor(band.strands / 2), w, h, t, 32 * dpr, top);
        grad.addColorStop(0, rgba(band.colors[0], 1));
        grad.addColorStop(1, rgba(band.colors[1], 1));
        ctx.save();
        ctx.filter = `blur(${Math.round(28 * dpr)}px)`;
        ctx.globalAlpha = band.opacity * env * 0.35;
        ctx.strokeStyle = grad;
        ctx.lineWidth = band.spread * 0.55 * dpr;
        ctx.beginPath();
        mid.forEach(([x, y], i) => (i ? ctx.lineTo(x, y) : ctx.moveTo(x, y)));
        ctx.stroke();
        ctx.restore();
        // Thin silk strands.
        ctx.strokeStyle = grad;
        ctx.lineWidth = 1.1 * dpr;
        for (let s = 0; s < band.strands; s++) {
          const a = strandAlpha(band, s, p);
          if (a <= 0.004) continue;
          ctx.globalAlpha = a;
          const pts = sampleStrand(band, s, w, h, t, 20 * dpr, top);
          ctx.beginPath();
          pts.forEach(([x, y], i) => (i ? ctx.lineTo(x, y) : ctx.moveTo(x, y)));
          ctx.stroke();
        }
      }
      ctx.globalAlpha = 1;
      ctx.globalCompositeOperation = "source-over";
    };

    /** Loop limited to ~40 fps. */
    const loop = (now: number): void => {
      raf = requestAnimationFrame(loop);
      if (document.hidden || now - last < 25) return;
      last = now;
      draw((now - t0) / 1000);
    };

    resize();
    draw((performance.now() - t0) / 1000);
    if (!paused) raf = requestAnimationFrame(loop);
    const onResize = (): void => {
      resize();
      draw((performance.now() - t0) / 1000);
    };
    window.addEventListener("resize", onResize);
    return () => {
      cancelAnimationFrame(raf);
      window.removeEventListener("resize", onResize);
    };
  }, [theme, intensity, paused, enabled]);

  if (!enabled) return null;
  return <canvas ref={ref} className="waves" aria-hidden />;
}

/**
 * Ambient light: three large, slowly drifting blurred colour fields plus subtle film grain.
 */
export function Ambient(): ReactNode {
  return (
    <>
      <div className="ambient" aria-hidden>
        <i />
        <i />
        <i />
      </div>
      <div className="grain" aria-hidden />
    </>
  );
}
