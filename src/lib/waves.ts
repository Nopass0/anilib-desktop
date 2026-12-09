/**
 * Math for the "silk" background: bands of thin luminous strands emerge right under the title
 * bar, slowly flow downward while spreading apart, and dissolve – like silk ribbons pouring out of
 * the title bar into the page. Pure functions; rendering lives in `WaveBackground.tsx`.
 * @module waves
 */
import { THEME_DEFS, themeById } from "./themes";
import type { Theme } from "./types";

/** One band (ribbon) of strands. */
export interface WaveBand {
  /** Gradient start/end colours along the ribbon. */
  colors: [string, string];
  /** Number of strands in the ribbon. */
  strands: number;
  /** Lowest point of the flow as a fraction of the viewport height. */
  reach: number;
  /** Seconds for one full descent cycle. */
  period: number;
  /** Cycle offset 0..1 (bands are staggered). */
  offset: number;
  /** Wave amplitude in px at full spread. */
  amplitude: number;
  /** Spatial frequency (waves per 1000 px). */
  frequency: number;
  /** Horizontal phase speed (radians / s). */
  speed: number;
  /** Phase offset. */
  phase: number;
  /** Max strand separation in px at the bottom of the flow. */
  spread: number;
  /** Peak opacity of the brightest strand. */
  opacity: number;
}

/** Palettes per theme (pairs of colours for each band), derived from the theme registry. */
export const WAVE_PALETTES: Readonly<Record<string, ReadonlyArray<[string, string]>>> = Object.fromEntries(THEME_DEFS.map((t) => [t.id, t.waves]));

/**
 * Builds bands for a theme.
 * @param theme Colour theme.
 * @param intensity 0..1 overall strength (opacity and amplitude).
 * @returns Bands with staggered cycles.
 */
export function makeBands(theme: Theme, intensity: number): WaveBand[] {
  const k = Math.min(1, Math.max(0, intensity));
  const calm = theme === "eyecare" ? 0.6 : 1;
  const palette = themeById(theme).waves;
  return palette.map((colors, i) => ({
    colors,
    strands: 18,
    reach: 0.78 + i * 0.06,
    period: (38 + i * 9) / calm,
    offset: i / palette.length,
    amplitude: (34 + i * 10) * (0.5 + 0.5 * k),
    frequency: 0.9 + i * 0.25,
    speed: (0.22 + i * 0.05) * calm * (i % 2 ? -1 : 1),
    phase: i * 2.1,
    spread: 70 + i * 26,
    opacity: (0.34 - i * 0.04) * (0.3 + 0.7 * k) * (theme === "eyecare" ? 0.7 : 1),
  }));
}

/**
 * Progress of a band through its descent cycle.
 * @param band Band.
 * @param t Time in seconds.
 * @returns 0 (just emerged under the title bar) … 1 (fully dissolved at the bottom).
 */
export function bandProgress(band: WaveBand, t: number): number {
  const p = (t / band.period + band.offset) % 1;
  return p < 0 ? p + 1 : p;
}

/**
 * Visibility envelope: fades in quickly after emerging, fades out slowly while descending.
 * @param p Cycle progress 0..1.
 * @returns Alpha multiplier 0..1.
 */
export function envelope(p: number): number {
  const fadeIn = Math.min(1, p / 0.12);
  const fadeOut = Math.min(1, (1 - p) / 0.55);
  return Math.max(0, Math.min(fadeIn, fadeOut));
}

/**
 * Y coordinate of one strand.
 *
 * The band's centre line descends with an ease-out curve (fast near the title bar, slow later),
 * strands fan out from it as the band descends, each strand is a sum of a long swell and a short
 * ripple with a per-strand phase shift (this is what makes the "silk" look).
 * @param band Band.
 * @param strand Strand index 0..strands-1.
 * @param x Horizontal position, px.
 * @param t Time, s.
 * @param height Viewport height, px.
 * @param top Y of the title bar bottom edge, px.
 * @returns Y in px.
 */
export function strandY(band: WaveBand, strand: number, x: number, t: number, height: number, top = 0): number {
  const p = bandProgress(band, t);
  const eased = 1 - (1 - p) ** 2.2;
  const centre = top + eased * (band.reach * height - top);
  const s = band.strands > 1 ? strand / (band.strands - 1) - 0.5 : 0;
  const spread = band.spread * (0.15 + 0.85 * eased);
  const f = (band.frequency / 1000) * Math.PI * 2;
  const amp = band.amplitude * (0.35 + 0.65 * eased);
  const swell = Math.sin(x * f + t * band.speed + band.phase + s * 1.6);
  const ripple = Math.sin(x * f * 2.4 - t * band.speed * 1.3 + band.phase * 0.7 + s * 2.4) * 0.28;
  return centre + s * spread + amp * (swell + ripple);
}

/**
 * Samples a strand across the width.
 * @param band Band.
 * @param strand Strand index.
 * @param width Width, px.
 * @param height Height, px.
 * @param t Time, s.
 * @param step Sampling step, px.
 * @param top Title bar bottom, px.
 * @returns Points left → right (both edges included).
 */
export function sampleStrand(band: WaveBand, strand: number, width: number, height: number, t: number, step = 18, top = 0): Array<[number, number]> {
  const n = Math.max(2, Math.ceil(width / step));
  const pts: Array<[number, number]> = [];
  for (let i = 0; i <= n; i++) {
    const x = (i / n) * width;
    pts.push([x, strandY(band, strand, x, t, height, top)]);
  }
  return pts;
}

/**
 * Opacity of a strand: brightest in the middle of the ribbon.
 * @param band Band.
 * @param strand Strand index.
 * @param p Cycle progress.
 */
export function strandAlpha(band: WaveBand, strand: number, p: number): number {
  const s = band.strands > 1 ? strand / (band.strands - 1) - 0.5 : 0;
  return band.opacity * envelope(p) * (1 - Math.abs(s) * 1.5) ** 1.4;
}

/**
 * Converts `#rrggbb` + alpha to `rgba(...)`.
 * @param hex Colour.
 * @param alpha 0..1 (clamped).
 */
export function rgba(hex: string, alpha: number): string {
  const m = /^#?([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(hex.trim());
  const a = Math.min(1, Math.max(0, alpha));
  if (!m) return `rgba(255,255,255,${a})`;
  const [r, g, b] = [m[1], m[2], m[3]].map((h) => Number.parseInt(h ?? "0", 16));
  return `rgba(${r},${g},${b},${a})`;
}
