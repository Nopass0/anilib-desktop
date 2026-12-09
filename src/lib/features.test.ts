import { describe, expect, it } from "vitest";
import { DEFAULT_SETTINGS } from "../state/settings";
import { qualityLabel } from "./player";
import { framePosition } from "./thumbs";
import { applyPreset, effectiveFilter, isNeutral, isNight, setKnob, shaderParams, signedPct, smoothstep } from "./videoFilter";

const base = DEFAULT_SETTINGS.videoFilter;

describe("video filter", () => {
  it("applies presets and marks custom edits", () => {
    const night = applyPreset(base, "night");
    expect(night.enabled).toBe(true);
    expect(night.warmth).toBeGreaterThan(0);
    expect(applyPreset(night, "off")).toMatchObject({ enabled: false, preset: "off", warmth: 0 });
    const custom = setKnob(night, "sharpness", 0.4);
    expect(custom).toMatchObject({ preset: "custom", sharpness: 0.4, enabled: true });
    expect(applyPreset(base, "unknown").preset).toBe("off");
  });

  it("switches to night automatically only when the filter is off", () => {
    const late = new Date(2026, 10, 6, 23, 30);
    const day = new Date(2026, 10, 6, 14, 0);
    expect(isNight(late) && !isNight(day)).toBe(true);
    expect(effectiveFilter(base, late)).toMatchObject({ autoNight: true });
    expect(effectiveFilter(base, day).autoNight).toBe(false);
    expect(effectiveFilter({ ...base, autoNight: false }, late).autoNight).toBe(false);
    const own = applyPreset(base, "vivid");
    expect(effectiveFilter(own, late)).toEqual({ filter: own, autoNight: false });
  });

  it("adaptive tone grows with frame brightness", () => {
    const f = { ...applyPreset(base, "off"), adaptive: 1, enabled: true };
    const dark = shaderParams(f, 0.1);
    const bright = shaderParams(f, 0.9);
    expect(dark.highlights).toBe(0);
    expect(bright.highlights).toBeGreaterThan(0.5);
    expect(bright.warmth).toBeGreaterThan(dark.warmth);
    expect(bright.brightness).toBeLessThan(dark.brightness);
  });

  it("detects neutral parameters", () => {
    expect(isNeutral(shaderParams(base, 0.5))).toBe(true);
    expect(isNeutral(shaderParams(applyPreset(base, "cinema"), 0.5))).toBe(false);
  });

  it("helpers", () => {
    expect(smoothstep(0, 1, -1)).toBe(0);
    expect(smoothstep(0, 1, 0.5)).toBe(0.5);
    expect(signedPct(0.25)).toBe("+25%");
    expect(signedPct(-0.1)).toBe("-10%");
  });
});

describe("quality labels", () => {
  it.each([
    [2160, "4K"],
    [1080, "1080p"],
    [1036, "1080p"],
    [720, "720p"],
    [690, "720p"],
    [480, "480p"],
    [345, "360p"],
  ])("%i → %s", (q, label) => {
    expect(qualityLabel(q)).toBe(label);
  });
});

describe("thumbnail positions", () => {
  it("are deterministic, varied and skip openings/endings", () => {
    const ps = [1, 2, 3, 146867, 999999].map(framePosition);
    for (const p of ps) {
      expect(p).toBeGreaterThanOrEqual(0.3);
      expect(p).toBeLessThan(0.7);
    }
    expect(framePosition(42)).toBe(framePosition(42));
    expect(new Set(ps).size).toBeGreaterThan(3);
  });
});

describe("extended picture effects", () => {
  it("presets set the new knobs and shader params carry them", () => {
    const noir = applyPreset(base, "noir");
    expect(noir.mono).toBe(1);
    const p = shaderParams(noir, 0.5);
    expect(p.mono).toBe(1);
    expect(p.vignette).toBeGreaterThan(0);
    expect(isNeutral(p)).toBe(false);
    expect(isNeutral(shaderParams(applyPreset(base, "off"), 0.5))).toBe(true);
    expect(setKnob(base, "warmth", -0.5).warmth).toBe(-0.5);
  });
});
