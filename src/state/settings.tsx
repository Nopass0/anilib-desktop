/**
 * Settings context: loads settings from the backend, applies the theme to `<html>` and exposes
 * an optimistic `update` function.
 * @module state/settings
 */
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { ipc } from "../lib/ipc";
import type { Settings } from "../lib/types";
import { themeById, themeVars } from "../lib/themes";

/** Defaults used until the backend answers (and in tests). Mirrors Rust `Settings::default`. */
export const DEFAULT_SETTINGS: Settings = {
  theme: "dark",
  waves: true,
  waveIntensity: 0.7,
  reduceMotion: false,
  videoNightFilter: false,
  preferredQuality: 1080,
  preferredTeam: null,
  preferredTranslation: null,
  autoplayNext: true,
  prefetchCount: 1,
  prefetchMaxQuality: true,
  connections: 6,
  cacheLimitGb: 10,
  downloadsDir: null,
  skipSeconds: 85,
  ocr: { langs: ["ja", "en"], intervalMs: 900, ignoreBottom: 0.15, autoTranslate: true, maxWidth: 1600 },
  translator: { engine: "builtin", endpoint: "http://127.0.0.1:11434", model: "qwen2.5:1.5b", targetLang: "Russian" },
  videoFilter: { enabled: false, preset: "off", brightness: 0, contrast: 0, saturation: 0, gamma: 1, warmth: 0, tint: 0, hue: 0, shadows: 0, mono: 0, sepia: 0, fade: 0, vignette: 0, grain: 0, highlights: 0, adaptive: 0, sharpness: 0, autoNight: true },
  audio: { enabled: false, preset: "flat", gains: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0], stereoWidth: 1, normalize: false, boost: 0 },
  uiScale: 0,
  cardSize: "m",
  startPage: "home",
  animations: "full",
  seekStep: 10,
  autoSkipOpening: false,
  seekPreview: true,
  cacheMaxAgeDays: 30,
  imageCacheMb: 1024,
  notifyDownloads: true,
  dimOpacity: 0.85,
  dimOtherScreens: true,
  subtitles: { enabled: true, size: 0.052, position: "bottom", margin: 0.07, background: "shadow", color: "#ffffff", highlight: "#ffd35a", animation: "fade", karaoke: false, reveal: false, weight: 700, offset: 0 },
  clips: { dir: null, height: 1920, fps: 60, bitrate: 14, watermark: true, subtitles: true, transition: "fade", blurFill: true },
  effect: "auto",
  surfaceOpacity: 0.86,
  parallax: {
    enabled: true,
    intensity: 0.6,
    shift: 18,
    useDepth: true,
    episodeThumbs: true,
    pausedVideo: true,
    upscale: true,
    preferGpu: true,
    renderMode: "moge3d",
    tension: 0.55,
    autoEffects: true,
    autoMotion: true,
  },
  sakuga: {
    enabled: false,
    interpolation: 0.65,
    upscale: 0.70,
  },
  d3Smart: {
    actionBoost: true,
    flashGuard: true,
    ambilight: true,
  },
  onboardingCompleted: false,
};

/**
 * Automatic interface scale for wide / ultra-wide windows.
 * @param width Window width in CSS pixels.
 * @returns Zoom factor (1 … 1.5).
 */
export function autoScale(width: number): number {
  if (width >= 4400) return 1.5;
  if (width >= 3400) return 1.35;
  if (width >= 2800) return 1.22;
  if (width >= 2300) return 1.1;
  return 1;
}

/** Context value. */
export interface SettingsContextValue {
  /** Current settings. */
  settings: Settings;
  /** `true` once loaded from the backend. */
  ready: boolean;
  /**
   * Merges a patch, applies it immediately and persists it.
   * @param patch Partial settings (nested objects are replaced, not merged).
   */
  update: (patch: Partial<Settings>) => Promise<void>;
}

const SettingsContext = createContext<SettingsContextValue | null>(null);

/**
 * Writes theme/motion attributes on `<html>` so CSS tokens switch.
 * @param s Settings.
 * @param root Element to update (default `document.documentElement`).
 */
export function applyThemeAttributes(
  s: Pick<Settings, "theme" | "reduceMotion"> & Partial<Pick<Settings, "animations" | "cardSize" | "surfaceOpacity" | "parallax">>,
  root: HTMLElement = document.documentElement,
): void {
  root.dataset["theme"] = s.theme;
  // Registry palette → CSS custom properties (overrides the static CSS themes).
  for (const [k, v] of Object.entries(themeVars(themeById(s.theme), s.surfaceOpacity ?? 0.86))) root.style.setProperty(k, v);
  root.dataset["motion"] = s.reduceMotion || s.animations === "none" ? "reduced" : s.animations === "reduced" ? "calm" : "full";
  root.dataset["cards"] = s.cardSize ?? "m";
  if (s.parallax) {
    root.style.setProperty("--parallax-intensity", String(s.parallax.intensity));
    root.style.setProperty("--parallax-shift", `${s.parallax.shift}px`);
  }
}

/**
 * Provider. Pass `initial` in tests to skip the backend.
 * @param props.children App tree.
 * @param props.initial Optional preset settings.
 */
export function SettingsProvider({ children, initial }: { children: ReactNode; initial?: Settings }): ReactNode {
  const [settings, setSettings] = useState<Settings>(initial ?? DEFAULT_SETTINGS);
  const [ready, setReady] = useState<boolean>(initial !== undefined);

  useEffect(() => {
    if (initial) return;
    let alive = true;
    ipc
      .settingsGet()
      .then((s) => {
        if (alive) setSettings({ ...DEFAULT_SETTINGS, ...s });
      })
      .catch(() => undefined)
      .finally(() => alive && setReady(true));
    return () => {
      alive = false;
    };
  }, [initial]);

  useEffect(() => applyThemeAttributes(settings), [settings]);

  // Latest value for building patches synchronously (state updaters run lazily in React 18+).
  const current = useRef<Settings>(settings);
  current.current = settings;

  // Saving is debounced (sliders fire dozens of changes per second) and a response is applied
  // only if nothing changed since it was sent — otherwise a stale answer would yank a slider back
  // in the middle of a drag.
  const seq = useRef(0);
  const timer = useRef(0);
  const update = useCallback(async (patch: Partial<Settings>) => {
    const next: Settings = { ...current.current, ...patch };
    current.current = next;
    setSettings(next);
    const mine = ++seq.current;
    window.clearTimeout(timer.current);
    await new Promise<void>((resolve) => {
      timer.current = window.setTimeout(resolve, 250);
    });
    if (mine !== seq.current) return;
    try {
      const saved = await ipc.settingsSet(current.current);
      if (mine === seq.current) {
        current.current = saved;
        setSettings(saved);
      }
    } catch {
      /* keep the optimistic value; the backend may be unavailable in tests */
    }
  }, []);

  const value = useMemo(() => ({ settings, ready, update }), [settings, ready, update]);
  return <SettingsContext.Provider value={value}>{children}</SettingsContext.Provider>;
}

/**
 * Reads the settings context.
 * @returns Context value.
 * @throws {Error} outside of {@link SettingsProvider}.
 */
export function useSettings(): SettingsContextValue {
  const v = useContext(SettingsContext);
  if (!v) throw new Error("useSettings must be used inside <SettingsProvider>");
  return v;
}

/**
 * Reads current settings when inside {@link SettingsProvider}, or falls back to
 * {@link DEFAULT_SETTINGS} in isolated component tests.
 */
export function useOptionalSettings(): Settings {
  return useContext(SettingsContext)?.settings ?? DEFAULT_SETTINGS;
}
