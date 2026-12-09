import { describe, expect, it } from "vitest";
import { anime } from "../test/fixtures";
import { altName, compareEpisodeNumbers, dayBucket, episodeLabel, formatBytes, formatTime, groupByDay, plural, scoreOf, timeAgo, titleName } from "./format";

describe("names", () => {
  it("prefers the Russian name and shows a different alternative", () => {
    expect(titleName(anime())).toBe("Провожающая в последний путь Фрирен");
    expect(altName(anime())).toBe("Sousou no Frieren");
    expect(titleName(anime({ rus_name: null, eng_name: " " }))).toBe("Sousou no Frieren");
    expect(altName(anime({ rus_name: null, eng_name: null }))).toBeNull();
  });
});

describe("plural", () => {
  it.each([
    [1, "серия"],
    [2, "серии"],
    [5, "серий"],
    [11, "серий"],
    [21, "серия"],
    [104, "серии"],
  ])("%i → %s", (n, form) => {
    expect(plural(n, ["серия", "серии", "серий"])).toBe(form);
  });
});

describe("numbers and time", () => {
  it("formats bytes", () => {
    expect(formatBytes(0)).toBe("0 Б");
    expect(formatBytes(1536)).toBe("1.5 КБ");
    expect(formatBytes(1024 ** 3 * 2.25)).toBe("2.3 ГБ");
    expect(formatBytes(Number.NaN)).toBe("0 Б");
  });
  it("formats clock time", () => {
    expect(formatTime(0)).toBe("0:00");
    expect(formatTime(65.9)).toBe("1:05");
    expect(formatTime(3725)).toBe("1:02:05");
    expect(formatTime(-3)).toBe("0:00");
  });
  it("parses scores", () => {
    expect(scoreOf(anime())).toBeCloseTo(9.35);
    expect(scoreOf(anime({ rating: null }))).toBe(0);
  });
  it("compares episode numbers numerically", () => {
    expect(["10", "2", "12.5", "1"].sort(compareEpisodeNumbers)).toEqual(["1", "2", "10", "12.5"]);
  });
});

describe("episode labels", () => {
  it("adds name and season", () => {
    expect(episodeLabel({ number: "3", name: "", season: "1" })).toBe("Серия 3");
    expect(episodeLabel({ number: "3", name: "Начало", season: "2" }, true)).toBe("S2 · Серия 3 · Начало");
  });
});

describe("dates", () => {
  const now = new Date(2026, 10, 6, 12, 0, 0);
  it("buckets days", () => {
    expect(dayBucket(new Date(2026, 10, 6, 1).toISOString(), now)).toBe("Сегодня");
    expect(dayBucket(new Date(2026, 10, 5, 23).toISOString(), now)).toBe("Вчера");
    expect(dayBucket(new Date(2026, 10, 3).toISOString(), now)).toMatch(/3 ноября/);
    expect(dayBucket(null, now)).toBe("Ранее");
    expect(dayBucket("garbage", now)).toBe("Ранее");
  });
  it("relative time", () => {
    expect(timeAgo(new Date(now.getTime() - 30_000).toISOString(), now)).toBe("только что");
    expect(timeAgo(new Date(now.getTime() - 5 * 60_000).toISOString(), now)).toBe("5 мин назад");
    expect(timeAgo(new Date(now.getTime() - 3 * 3600_000).toISOString(), now)).toBe("3 ч назад");
    expect(timeAgo(new Date(now.getTime() - 50 * 3600_000).toISOString(), now)).toBe("2 дн назад");
  });
  it("groups consecutive items by day", () => {
    const items = [new Date(2026, 10, 6, 9), new Date(2026, 10, 6, 8), new Date(2026, 10, 5, 8)].map((d) => d.toISOString());
    const g = groupByDay(items, (x) => x, now);
    expect(g.map(([k, v]) => [k, v.length])).toEqual([
      ["Сегодня", 2],
      ["Вчера", 1],
    ]);
  });
});

describe("player bar density", () => {
  it("folds buttons on narrow players", async () => {
    const { controlsDensity } = await import("./player");
    expect(controlsDensity(1400)).toBe(0);
    expect(controlsDensity(700)).toBe(1);
    expect(controlsDensity(420)).toBe(2);
  });
});
