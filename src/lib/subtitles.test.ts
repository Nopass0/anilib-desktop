import { describe, expect, it } from "vitest";
import { activeCues, cueEnvelope, cueWords, currentWordIndex, parseAss, parseSubtitles, parseTime, parseVtt, wrapWords } from "./subtitles";

const VTT = `WEBVTT

1
00:00:01.500 --> 00:00:03.000 align:center
<i>Привет</i>, мир!

00:04.000 --> 00:06.250
Вторая
строка
`;

const ASS = `[Script Info]
Title: test

[V4+ Styles]
Format: Name, Fontname
Style: Default,Arial

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
Dialogue: 0,0:00:01.00,0:00:02.50,Default,,0,0,0,,{\\an8\\fad(100,100)}Знак, с запятой\\Nвторая
Dialogue: 0,0:00:03.00,0:00:05.00,Default,,0,0,0,,{\\k50}Ка{\\k100}ра{\\k50}оке
Dialogue: 0,0:00:06.00,0:00:07.00,Default,,0,0,0,,{\\p1}m 0 0 l 10 10{\\p0}
Comment: 0,0:00:08.00,0:00:09.00,Default,,0,0,0,,скрыто
`;

describe("subtitle parsing", () => {
  it("parses timestamps", () => {
    expect(parseTime("00:01:02.500")).toBe(62.5);
    expect(parseTime("1:02.25")).toBe(62.25);
    expect(parseTime("0:00:01.50")).toBe(1.5);
    expect(parseTime("00:00:03,200")).toBe(3.2);
    expect(parseTime("bad")).toBeNaN();
  });

  it("parses WebVTT with markup and multi-line cues", () => {
    const c = parseVtt(VTT);
    expect(c).toHaveLength(2);
    expect(c[0]).toMatchObject({ start: 1.5, end: 3, text: "Привет, мир!" });
    expect(c[1]?.text).toBe("Вторая\nстрока");
  });

  it("parses ASS: commas in text, line breaks, karaoke, skips drawings/comments", () => {
    const c = parseAss(ASS);
    expect(c.map((x) => x.text)).toEqual(["Знак, с запятой\nвторая", "Караоке"]);
    expect(c[1]?.words?.map((w) => [w.text, w.start, w.end])).toEqual([
      ["Ка", 3, 3.5],
      ["ра", 3.5, 4.5],
      ["оке", 4.5, 5],
    ]);
    expect(parseSubtitles(ASS, "unknown")).toHaveLength(2);
  });
});

describe("timing helpers", () => {
  const cues = parseVtt(VTT);
  it("finds active cues", () => {
    expect(activeCues(cues, 2).map((c) => c.text)).toEqual(["Привет, мир!"]);
    expect(activeCues(cues, 3.5)).toEqual([]);
    expect(activeCues(cues, 5)).toHaveLength(1);
  });

  it("distributes words and finds the current one", () => {
    const w = cueWords({ start: 0, end: 10, text: "один два три" });
    expect(w).toHaveLength(3);
    expect(w[0]?.start).toBe(0);
    expect((w[2]?.end ?? 0) <= 9.2 + 1e-9).toBe(true);
    expect(currentWordIndex(w, -1)).toBe(-1);
    expect(currentWordIndex(w, 9)).toBe(2);
  });

  it("animates in and out", () => {
    const c = { start: 1, end: 2, text: "x" };
    expect(cueEnvelope(c, 1)).toBe(0);
    expect(cueEnvelope(c, 1.5)).toBe(1);
    expect(cueEnvelope(c, 1.99)).toBeLessThan(0.1);
  });

  it("wraps words to width", () => {
    const ctx = { measureText: (s: string) => ({ width: s.length * 10 }) } as unknown as CanvasRenderingContext2D;
    expect(wrapWords(ctx, ["aaaa", "bbbb", "cccc"], 95)).toEqual([[0, 1], [2]]);
  });
});

describe("subtitle sources", () => {
  it("collects one file per player from a real episode payload", async () => {
    const { subtitleSourcesOf } = await import("./subtitles");
    const players = [
      { id: 671608, team: "Crunchyroll.Subtitles", subtitles: [{ id: 1, format: "ass", src: "https://api.cdnlibs.org/a.ass" }, { id: 2, format: "vtt", src: "https://api.cdnlibs.org/a.vtt" }] },
      { id: 672044, team: "AniLiberty", subtitles: [{ id: 3, format: "vtt", src: "https://api.cdnlibs.org/b.vtt" }] },
      { id: 671666, team: "Kazoku", subtitles: [] },
      { id: 1, team: "Kodik", subtitles: null },
      { id: 2, team: "Dup", subtitles: [{ id: 4, format: "ass", src: "https://api.cdnlibs.org/a.ass" }] },
    ];
    const s = subtitleSourcesOf(players, (p) => p.team);
    expect(s.map((x) => [x.id, x.format, x.label])).toEqual([
      ["671608", "ass", "Crunchyroll.Subtitles · ASS"],
      ["672044", "vtt", "AniLiberty · VTT"],
    ]);
  });
});
