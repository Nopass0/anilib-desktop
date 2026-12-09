/**
 * Video picture filter model: presets, automatic night mode and conversion to shader uniforms.
 * Pure functions (GPU rendering lives in `player/glRenderer.ts`).
 * @module videoFilter
 */
import type { VideoFilter } from "./types";

/** Adjustable numeric fields. */
export type FilterKnob = "brightness" | "contrast" | "saturation" | "gamma" | "warmth" | "tint" | "hue" | "shadows" | "mono" | "sepia" | "fade" | "vignette" | "grain" | "highlights" | "adaptive" | "sharpness";

/** Preset definition. */
export interface FilterPreset {
  id: string;
  name: string;
  hint: string;
  values: Pick<VideoFilter, FilterKnob>;
}

/** Neutral values. */
export const NEUTRAL: Pick<VideoFilter, FilterKnob> = { brightness: 0, contrast: 0, saturation: 0, gamma: 1, warmth: 0, tint: 0, hue: 0, shadows: 0, mono: 0, sepia: 0, fade: 0, vignette: 0, grain: 0, highlights: 0, adaptive: 0, sharpness: 0 };

/** Built-in presets. */
export const PRESETS: readonly FilterPreset[] = [
  { id: "off", name: "Оригинал", hint: "Без обработки", values: NEUTRAL },
  { id: "night", name: "Ночь", hint: "Тёплый тон, мягкие белые", values: { ...NEUTRAL, brightness: -0.08, warmth: 0.6, highlights: 0.55, adaptive: 0.7, saturation: -0.08 } },
  { id: "cinema", name: "Кино", hint: "Глубже контраст", values: { ...NEUTRAL, contrast: 0.18, saturation: 0.05, gamma: 0.94, highlights: 0.25 } },
  { id: "vivid", name: "Ярко", hint: "Сочные цвета", values: { ...NEUTRAL, saturation: 0.3, contrast: 0.1, sharpness: 0.25 } },
  { id: "anime", name: "Чёткость", hint: "Резче линии", values: { ...NEUTRAL, sharpness: 0.55, contrast: 0.06 } },
  { id: "soft", name: "Мягко", hint: "Меньше яркости", values: { ...NEUTRAL, brightness: -0.12, highlights: 0.4, adaptive: 0.4, contrast: -0.08 } },
  { id: "teal", name: "Блокбастер", hint: "Бирюза и оранж", values: { ...NEUTRAL, contrast: 0.16, saturation: 0.12, warmth: 0.25, tint: -0.12, shadows: -0.1, vignette: 0.25 } },
  { id: "cool", name: "Холод", hint: "Голубоватый тон", values: { ...NEUTRAL, warmth: -0.55, contrast: 0.06, saturation: -0.05 } },
  { id: "matte", name: "Матовый", hint: "Мягкие чёрные", values: { ...NEUTRAL, fade: 0.45, contrast: -0.06, saturation: -0.1, vignette: 0.15 } },
  { id: "retro", name: "Плёнка", hint: "Зерно и тёплый тон", values: { ...NEUTRAL, sepia: 0.25, fade: 0.3, grain: 0.45, vignette: 0.4, saturation: -0.15 } },
  { id: "noir", name: "Нуар", hint: "Чёрно-белое кино", values: { ...NEUTRAL, mono: 1, contrast: 0.3, vignette: 0.5, grain: 0.3 } },
  { id: "dream", name: "Мечта", hint: "Светлый пастельный", values: { ...NEUTRAL, brightness: 0.06, shadows: 0.25, highlights: 0.35, saturation: 0.1, fade: 0.25, tint: 0.08 } },
];

/** Slider groups of the picture panel. */
export const KNOB_GROUPS: ReadonlyArray<{ title: string; keys: readonly FilterKnob[] }> = [
  { title: "Свет", keys: ["brightness", "contrast", "gamma", "shadows", "highlights", "adaptive"] },
  { title: "Цвет", keys: ["saturation", "warmth", "tint", "hue", "mono", "sepia"] },
  { title: "Эффекты", keys: ["sharpness", "vignette", "grain", "fade"] },
];

/** Slider metadata for the panel. */
export const KNOBS: ReadonlyArray<{ key: FilterKnob; label: string; min: number; max: number; step: number; format: (v: number) => string }> = [
  { key: "brightness", label: "Яркость", min: -1, max: 1, step: 0.01, format: signedPct },
  { key: "contrast", label: "Контраст", min: -1, max: 1, step: 0.01, format: signedPct },
  { key: "saturation", label: "Насыщенность", min: -1, max: 1, step: 0.01, format: signedPct },
  { key: "gamma", label: "Гамма", min: 0.5, max: 2, step: 0.01, format: (v) => v.toFixed(2) },
  { key: "warmth", label: "Температура", min: -1, max: 1, step: 0.01, format: signedPct },
  { key: "tint", label: "Оттенок", min: -1, max: 1, step: 0.01, format: signedPct },
  { key: "hue", label: "Сдвиг цвета", min: -1, max: 1, step: 0.01, format: (v) => `${Math.round(v * 180)}°` },
  { key: "shadows", label: "Тени", min: -1, max: 1, step: 0.01, format: signedPct },
  { key: "mono", label: "Чёрно-белое", min: 0, max: 1, step: 0.01, format: pct },
  { key: "sepia", label: "Сепия", min: 0, max: 1, step: 0.01, format: pct },
  { key: "fade", label: "Матовость", min: 0, max: 1, step: 0.01, format: pct },
  { key: "vignette", label: "Виньетка", min: 0, max: 1, step: 0.01, format: pct },
  { key: "grain", label: "Зерно", min: 0, max: 1, step: 0.01, format: pct },
  { key: "highlights", label: "Смягчение светлых", min: 0, max: 1, step: 0.01, format: pct },
  { key: "adaptive", label: "Адаптивный тон", min: 0, max: 1, step: 0.01, format: pct },
  { key: "sharpness", label: "Резкость", min: 0, max: 1, step: 0.01, format: pct },
];

/**
 * Formats 0..1 as a percentage.
 * @param v Value.
 */
export function pct(v: number): string {
  return `${Math.round(v * 100)}%`;
}

/**
 * Formats −1..1 as a signed percentage.
 * @param v Value.
 */
export function signedPct(v: number): string {
  const n = Math.round(v * 100);
  return n > 0 ? `+${n}%` : `${n}%`;
}

/**
 * Whether the local time is "night" (21:00–06:59).
 * @param d Time.
 */
export function isNight(d: Date): boolean {
  const h = d.getHours();
  return h >= 21 || h < 7;
}

/**
 * Applies a preset to a filter.
 * @param f Current filter.
 * @param id Preset id.
 * @returns New filter (enabled unless the preset is `off`).
 */
export function applyPreset(f: VideoFilter, id: string): VideoFilter {
  const p = PRESETS.find((x) => x.id === id) ?? PRESETS[0];
  return { ...f, ...(p?.values ?? NEUTRAL), preset: p?.id ?? "off", enabled: (p?.id ?? "off") !== "off" };
}

/**
 * Changes one knob (switches the preset to `custom`).
 * @param f Filter.
 * @param key Knob.
 * @param value New value.
 */
export function setKnob(f: VideoFilter, key: FilterKnob, value: number): VideoFilter {
  return { ...f, [key]: value, preset: "custom", enabled: true };
}

/**
 * The filter that should actually be applied now: when auto-night is on, the filter is off and it
 * is night, the night preset is used.
 * @param f Saved filter.
 * @param now Current time.
 * @returns Effective filter and whether auto-night kicked in.
 */
export function effectiveFilter(f: VideoFilter, now: Date): { filter: VideoFilter; autoNight: boolean } {
  if (!f.enabled && f.autoNight && isNight(now)) return { filter: applyPreset(f, "night"), autoNight: true };
  return { filter: f, autoNight: false };
}

/** Uniform values consumed by the shader. */
export interface ShaderParams {
  brightness: number;
  contrast: number;
  saturation: number;
  gamma: number;
  warmth: number;
  highlights: number;
  sharpness: number;
  tint: number;
  hue: number;
  shadows: number;
  mono: number;
  sepia: number;
  fade: number;
  vignette: number;
  grain: number;
}

/**
 * Smooth Hermite step.
 * @param a Lower edge.
 * @param b Upper edge.
 * @param x Value.
 */
export function smoothstep(a: number, b: number, x: number): number {
  const t = Math.min(1, Math.max(0, (x - a) / (b - a)));
  return t * t * (3 - 2 * t);
}

/**
 * Computes shader uniforms. Adaptive tone measures how bright the current frame is and, on bright
 * frames, adds extra highlight compression and warmth (gentle on the eyes at night).
 * @param f Effective filter.
 * @param frameLuma Average frame luminance 0..1.
 */
export function shaderParams(f: VideoFilter, frameLuma: number): ShaderParams {
  const bright = smoothstep(0.38, 0.72, frameLuma) * f.adaptive;
  return {
    brightness: f.brightness - bright * 0.12,
    contrast: f.contrast,
    saturation: f.saturation,
    gamma: f.gamma,
    warmth: Math.max(-1, Math.min(1, (f.warmth ?? 0) + bright * 0.35)),
    highlights: Math.min(1, f.highlights + bright * 0.6),
    sharpness: f.sharpness,
    tint: f.tint ?? 0,
    hue: f.hue ?? 0,
    shadows: f.shadows ?? 0,
    mono: f.mono ?? 0,
    sepia: f.sepia ?? 0,
    fade: f.fade ?? 0,
    vignette: f.vignette ?? 0,
    grain: f.grain ?? 0,
  };
}

/**
 * Whether the filter changes the picture at all (skip GPU work when neutral).
 * @param p Shader params.
 */
export function isNeutral(p: ShaderParams): boolean {
  const zero = (v: number): boolean => Math.abs(v) < 1e-3;
  return [p.brightness, p.contrast, p.saturation, p.gamma - 1, p.warmth, p.highlights, p.sharpness, p.tint, p.hue, p.shadows, p.mono, p.sepia, p.fade, p.vignette, p.grain].every(zero);
}
