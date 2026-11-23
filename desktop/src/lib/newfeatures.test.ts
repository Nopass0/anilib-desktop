import { describe, expect, it, vi } from "vitest";
import { computeStats, dayKey, formatDuration, heatLevel, isFinished } from "./stats";
import { buildCustomTheme, customThemeId, luminance, mixHex, parseCustomTheme, randomThemeId, rotateHue, THEME_DEFS, themeById } from "./themes";
import { randomTitle } from "./random";
import { directSrc, imgSrc, setImageBase } from "./img";
import { handleHotkey, isTyping, type HotkeyActions } from "../components/GlobalHotkeys";
import type { AnimeSummary, WatchEntry } from "./types";

const DAY = 86_400_000;

function entry(animeId: number, episodeId: number, at: number, position = 1200, duration = 1440): WatchEntry {
  return { animeId, slugUrl: `${animeId}--x`, title: `T${animeId}`, cover: null, episodeId, episodeNumber: String(episodeId), position, duration, updatedAt: at };
}

describe("stats", () => {
  const now = new Date(2026, 10, 14, 20, 0).getTime();

  it("counts totals, finished episodes and titles", () => {
    const s = computeStats([entry(1, 1, now - 1000, 1400), entry(1, 2, now - 2000, 300), entry(2, 3, now - 3 * DAY, 1440)], now);
    expect(s.episodes).toBe(3);
    expect(s.finished).toBe(2);
    expect(s.titles).toBe(2);
    expect(s.totalSeconds).toBe(1400 + 300 + 1440);
    expect(s.top[0]?.animeId).toBe(1);
  });

  it("computes streaks", () => {
    const s = computeStats([entry(1, 1, now), entry(1, 2, now - DAY), entry(1, 3, now - 2 * DAY), entry(1, 4, now - 10 * DAY), entry(1, 5, now - 11 * DAY)], now);
    expect(s.streak).toBe(3);
    expect(s.bestStreak).toBe(3);
    expect(s.activeDays).toBe(5);
  });

  it("streak is zero after a gap", () => {
    expect(computeStats([entry(1, 1, now - 3 * DAY)], now).streak).toBe(0);
  });

  it("heatmap covers whole weeks ending on Sunday and includes today", () => {
    const s = computeStats([entry(1, 1, now)], now, 4);
    expect(s.heatmap).toHaveLength(28);
    expect(new Date(s.heatmap[27]!.date).getDay()).toBe(0);
    expect(new Date(s.heatmap[0]!.date).getDay()).toBe(1);
    expect(s.heatmap.find((d) => d.key === dayKey(now))?.seconds).toBe(1200);
  });

  it("clamps position to duration and formats", () => {
    expect(computeStats([entry(1, 1, now, 5000, 1440)], now).totalSeconds).toBe(1440);
    expect(isFinished({ position: 10, duration: 100 })).toBe(true);
    expect(formatDuration(600)).toBe("10 мин");
    expect(formatDuration(3 * 3600 + 120)).toBe("3 ч 2 мин");
    expect(formatDuration(50 * 3600)).toBe("2 д 2 ч");
    expect(heatLevel(0, 10)).toBe(0);
    expect(heatLevel(10, 10)).toBe(4);
    expect(heatLevel(1, 10)).toBe(1);
  });
});

describe("themes", () => {
  it("has unique ids", () => {
    expect(new Set(THEME_DEFS.map((t) => t.id)).size).toBe(THEME_DEFS.length);
    expect(THEME_DEFS.length).toBeGreaterThanOrEqual(26);
  });

  it("round-trips custom theme ids", () => {
    const id = customThemeId("#ff00aa", "#101020", "snow");
    expect(parseCustomTheme(id)).toEqual({ accent: "#ff00aa", bg: "#101020", effect: "snow" });
    expect(themeById(id).accent[0]).toBe("#ff00aa");
    expect(themeById(id).effect).toBe("snow");
    expect(parseCustomTheme("custom:nope:#000")).toBeNull();
    expect(themeById("custom:bad").id).toBe("dark");
  });

  it("darkens bright custom backgrounds", () => {
    const t = buildCustomTheme("#88ccff", "#ffffff");
    expect(luminance(t.bg)).toBeLessThanOrEqual(0.03);
  });

  it("colour helpers", () => {
    expect(mixHex("#000000", "#ffffff", 0.5)).toBe("#808080");
    expect(rotateHue("#ff0000", 120)).toBe("#00ff00");
  });

  it("random theme differs from current", () => {
    for (let i = 0; i < 20; i++) expect(randomThemeId("dark")).not.toBe("dark");
  });
});

describe("randomTitle", () => {
  const a = { slug_url: "1--a" } as AnimeSummary;
  it("picks from a random page", async () => {
    const catalog = vi.fn(async () => ({ items: [a] }));
    expect(await randomTitle({}, () => 0.5, catalog)).toBe(a);
    expect(catalog).toHaveBeenCalledWith(expect.objectContaining({ page: 8, sortBy: "rating_score" }));
  });
  it("falls back to page 1 and to null", async () => {
    const catalog = vi.fn(async (f: { page?: number }) => ({ items: f.page === 1 ? [a] : [] }));
    expect(await randomTitle({}, () => 0.9, catalog)).toBe(a);
    expect(await randomTitle({}, () => 0.9, async () => ({ items: [] }))).toBeNull();
  });
});

describe("img fallback", () => {
  it("direct url ignores the proxy", () => {
    setImageBase("http://127.0.0.1:1/t/img?u=");
    expect(imgSrc("https://cover.mixlib.me/a.jpg")).toContain("127.0.0.1");
    expect(directSrc("//cover.mixlib.me/a.jpg")).toBe("https://cover.mixlib.me/a.jpg");
    expect(directSrc(null)).toBe("");
    setImageBase(null);
  });
});

describe("hotkeys", () => {
  const mk = (): HotkeyActions => ({ go: vi.fn(), randomTitle: vi.fn(), randomTheme: vi.fn(), fullscreen: vi.fn(), help: vi.fn(), top: vi.fn() });
  const ev = (o: Partial<KeyboardEvent>) => ({ key: "", code: "", ctrlKey: false, metaKey: false, shiftKey: false, altKey: false, ...o });

  it("switches pages with Ctrl+digit", () => {
    const a = mk();
    expect(handleHotkey(ev({ code: "Digit4", ctrlKey: true }), a, false)).toBe(true);
    expect(a.go).toHaveBeenCalledWith("/stats");
    expect(handleHotkey(ev({ code: "Digit9", ctrlKey: true }), a, false)).toBe(false);
  });

  it("runs other shortcuts", () => {
    const a = mk();
    handleHotkey(ev({ code: "KeyG", ctrlKey: true }), a, false);
    handleHotkey(ev({ code: "KeyT", ctrlKey: true, shiftKey: true }), a, false);
    handleHotkey(ev({ key: "F1" }), a, false);
    handleHotkey(ev({ key: ",", ctrlKey: true }), a, false);
    expect(a.randomTitle).toHaveBeenCalled();
    expect(a.randomTheme).toHaveBeenCalled();
    expect(a.help).toHaveBeenCalled();
    expect(a.go).toHaveBeenCalledWith("/settings");
  });

  it("leaves Home to the player", () => {
    const a = mk();
    expect(handleHotkey(ev({ key: "Home" }), a, true)).toBe(false);
    expect(handleHotkey(ev({ key: "Home" }), a, false)).toBe(true);
    expect(handleHotkey(ev({ key: "g" }), a, false)).toBe(false);
  });

  it("detects typing targets", () => {
    expect(isTyping(document.createElement("input"))).toBe(true);
    expect(isTyping(document.createElement("div"))).toBe(false);
    expect(isTyping(null)).toBe(false);
  });
});
