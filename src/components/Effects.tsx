/**
 * Theme background effects: falling sakura petals, snow, rising sparks, twinkling stars (with an
 * occasional shooting star) and an animated aurora. Canvas-based, capped at 30 fps, paused while the
 * window is hidden or a video plays; respects reduced motion.
 * @module components/Effects
 */
import { useEffect, useRef, type ReactNode } from "react";
import type { ThemeEffect } from "../lib/themes";

/** One particle. */
interface P {
  x: number;
  y: number;
  vx: number;
  vy: number;
  r: number;
  a: number;
  rot: number;
  vr: number;
  phase: number;
}

/**
 * Creates a particle for an effect.
 * @param kind Effect.
 * @param w Width.
 * @param h Height.
 * @param anywhere Spawn anywhere (initial fill) instead of at the edge.
 */
export function spawn(kind: ThemeEffect, w: number, h: number, anywhere: boolean): P {
  const rnd = Math.random;
  const base: P = { x: rnd() * w, y: anywhere ? rnd() * h : -20, vx: 0, vy: 0, r: 2, a: 1, rot: rnd() * Math.PI * 2, vr: (rnd() - 0.5) * 0.02, phase: rnd() * Math.PI * 2 };
  switch (kind) {
    case "petals":
      return { ...base, vx: 0.25 + rnd() * 0.35, vy: 0.45 + rnd() * 0.5, r: 5 + rnd() * 5, a: 0.55 + rnd() * 0.35 };
    case "snow":
      return { ...base, vx: (rnd() - 0.5) * 0.2, vy: 0.3 + rnd() * 0.6, r: 1 + rnd() * 2.4, a: 0.35 + rnd() * 0.5 };
    case "sparks":
      return { ...base, y: anywhere ? rnd() * h : h + 10, vx: (rnd() - 0.5) * 0.3, vy: -(0.3 + rnd() * 0.7), r: 0.8 + rnd() * 1.8, a: 0.4 + rnd() * 0.6 };
    case "stars":
      return { ...base, y: rnd() * h, vx: 0, vy: 0, r: 0.5 + rnd() * 1.4, a: 0.2 + rnd() * 0.7 };
    default:
      return base;
  }
}

/** Particle counts per effect (per 1000×1000 px). */
const DENSITY: Partial<Record<ThemeEffect, number>> = { petals: 22, snow: 70, sparks: 40, stars: 110 };

/**
 * Canvas particle layer.
 * @param props.kind Effect.
 * @param props.color Particle colour.
 * @param props.paused Freeze.
 */
export function Particles({ kind, color, paused }: { kind: ThemeEffect; color: string; paused: boolean }): ReactNode {
  const ref = useRef<HTMLCanvasElement | null>(null);
  useEffect(() => {
    const c = ref.current;
    const ctx = c?.getContext("2d");
    if (!c || !ctx || !DENSITY[kind]) return;
    let w = 0;
    let h = 0;
    let parts: P[] = [];
    let raf = 0;
    let last = 0;
    let shooting: { x: number; y: number; life: number } | null = null;
    /** Resizes and refills. */
    const resize = (): void => {
      w = c.width = window.innerWidth;
      h = c.height = window.innerHeight;
      const n = Math.round(((DENSITY[kind] ?? 0) * w * h) / 1_000_000);
      parts = Array.from({ length: n }, () => spawn(kind, w, h, true));
    };
    /** Draws one frame. */
    const frame = (now: number): void => {
      raf = requestAnimationFrame(frame);
      if (document.hidden || now - last < 33) return;
      const dt = Math.min(3, (now - last) / 16.7 || 1);
      last = now;
      ctx.clearRect(0, 0, w, h);
      ctx.fillStyle = color;
      for (let i = 0; i < parts.length; i++) {
        const p = parts[i] as P;
        p.phase += 0.02 * dt;
        p.x += (p.vx + Math.sin(p.phase) * (kind === "petals" ? 0.6 : 0.15)) * dt;
        p.y += p.vy * dt;
        p.rot += p.vr * dt;
        const out = p.y > h + 30 || p.y < -40 || p.x > w + 40 || p.x < -40;
        if (out) parts[i] = spawn(kind, w, h, false);
        let alpha = p.a;
        if (kind === "stars") alpha = p.a * (0.55 + 0.45 * Math.sin(p.phase * 1.7));
        if (kind === "sparks") alpha = p.a * Math.min(1, p.y / (h * 0.6));
        ctx.globalAlpha = Math.max(0, alpha);
        if (kind === "petals") {
          ctx.save();
          ctx.translate(p.x, p.y);
          ctx.rotate(p.rot);
          ctx.scale(1, 0.55 + 0.35 * Math.sin(p.phase));
          ctx.beginPath();
          ctx.ellipse(0, 0, p.r, p.r * 0.62, 0, 0, Math.PI * 2);
          ctx.fill();
          ctx.restore();
        } else {
          if (kind === "sparks") {
            ctx.shadowColor = color;
            ctx.shadowBlur = 8;
          }
          ctx.beginPath();
          ctx.arc(p.x, p.y, p.r, 0, Math.PI * 2);
          ctx.fill();
          ctx.shadowBlur = 0;
        }
      }
      if (kind === "stars") {
        if (!shooting && Math.random() < 0.002) shooting = { x: Math.random() * w * 0.7, y: Math.random() * h * 0.3, life: 1 };
        if (shooting) {
          const s = shooting;
          ctx.globalAlpha = s.life;
          const g = ctx.createLinearGradient(s.x, s.y, s.x - 120, s.y - 40);
          g.addColorStop(0, color);
          g.addColorStop(1, "transparent");
          ctx.strokeStyle = g;
          ctx.lineWidth = 1.5;
          ctx.beginPath();
          ctx.moveTo(s.x, s.y);
          ctx.lineTo(s.x - 120, s.y - 40);
          ctx.stroke();
          s.x += 9 * dt;
          s.y += 3 * dt;
          s.life -= 0.02 * dt;
          if (s.life <= 0) shooting = null;
        }
      }
      ctx.globalAlpha = 1;
    };
    resize();
    if (!paused) raf = requestAnimationFrame(frame);
    else frame(performance.now() + 100);
    window.addEventListener("resize", resize);
    return () => {
      cancelAnimationFrame(raf);
      window.removeEventListener("resize", resize);
    };
  }, [kind, color, paused]);
  if (!DENSITY[kind]) return null;
  return <canvas ref={ref} className="fx-canvas" aria-hidden />;
}

/**
 * Animated aurora curtains (pure CSS).
 * @param props.paused Freeze the animation.
 */
export function Aurora({ paused }: { paused: boolean }): ReactNode {
  return (
    <div className={`fx-aurora ${paused ? "paused" : ""}`} aria-hidden>
      <i />
      <i />
      <i />
    </div>
  );
}
