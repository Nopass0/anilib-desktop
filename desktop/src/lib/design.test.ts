import { describe, expect, it } from "vitest";
import { nextSlide } from "../components/HomeBlocks";
import { spawn } from "../components/Effects";
import { groupMoments } from "../pages/MomentsPage";
import { effectFor, rgbOf, THEME_DEFS, themeById, themeVars } from "./themes";
import { fitText, pickMime } from "./clipRender";

describe("theme registry", () => {
  it("has many unique themes with complete palettes", () => {
    expect(THEME_DEFS.length).toBeGreaterThanOrEqual(16);
    expect(new Set(THEME_DEFS.map((t) => t.id)).size).toBe(THEME_DEFS.length);
    for (const t of THEME_DEFS) {
      expect(t.bg).toMatch(/^#[0-9a-f]{6}$/i);
      expect(t.waves.length).toBeGreaterThan(0);
    }
  });
  it("falls back and builds CSS variables", () => {
    expect(themeById("nope").id).toBe("dark");
    const v = themeVars(themeById("sakura"), 0.9);
    expect(v["--bg-0"]).toBe("#201a1e");
    expect(v["--panel"]).toBe(`rgba(${rgbOf("#2a2228")}, 0.9)`);
    expect(themeVars(themeById("dark"), 5)["--surface-o"]).toBe("1");
    expect(rgbOf("#ff8000")).toBe("255, 128, 0");
  });
  it("resolves effects", () => {
    expect(effectFor(themeById("sakura"), "auto")).toBe("petals");
    expect(effectFor(themeById("sakura"), "snow")).toBe("snow");
    expect(effectFor(themeById("dark"), "bogus")).toBe("waves");
  });
});

describe("effects and home", () => {
  it("spawns particles inside or at the edge", () => {
    const p = spawn("snow", 100, 100, false);
    expect(p.y).toBeLessThan(0);
    expect(p.vy).toBeGreaterThan(0);
    const s = spawn("sparks", 100, 100, false);
    expect(s.y).toBeGreaterThan(100);
    expect(s.vy).toBeLessThan(0);
    const st = spawn("stars", 100, 100, true);
    expect(st.vx).toBe(0);
  });
  it("wraps carousel slides", () => {
    expect(nextSlide(0, 3, -1)).toBe(2);
    expect(nextSlide(2, 3, 1)).toBe(0);
    expect(nextSlide(0, 0, 1)).toBe(0);
  });
});

describe("clip render helpers", () => {
  it("prefers MP4 and falls back to WebM", () => {
    expect(pickMime((m) => m.startsWith("video/mp4"))).toEqual({ mime: "video/mp4;codecs=avc1.640033,mp4a.40.2", ext: "mp4" });
    expect(pickMime((m) => m === "video/webm;codecs=vp9,opus").ext).toBe("webm");
    expect(pickMime(() => false)).toEqual({ mime: "video/webm", ext: "webm" });
  });
  it("truncates captions to width", () => {
    const ctx = { measureText: (s: string) => ({ width: s.length * 10 }) } as unknown as CanvasRenderingContext2D;
    expect(fitText(ctx, "короткий", 200)).toBe("короткий");
    expect(fitText(ctx, "очень длинное название тайтла", 100)).toMatch(/…$/);
  });
});

describe("moments", () => {
  it("groups by title keeping order", () => {
    const m = (id: string, animeId: number) => ({ id, animeId, slugUrl: "s", title: `T${animeId}`, episodeId: 1, episodeNumber: "1", time: 1, note: "", createdAt: 0 });
    const g = groupMoments([m("a", 2), m("b", 1), m("c", 2)]);
    expect(g.map((x) => [x.animeId, x.items.length])).toEqual([
      [2, 2],
      [1, 1],
    ]);
  });
});
