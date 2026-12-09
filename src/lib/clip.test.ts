import { describe, expect, it } from "vitest";
import { centerFromLeft, cropAt, cropRect, easeInOut, MAX_CLIP_SECONDS, normalizeRange, outputSize, transitionAt, upsertKey } from "./clip";

const C = { x: 0.5, y: 0.5, zoom: 1 };

describe("crop keyframes", () => {
  it("holds outside and eases between keys", () => {
    const keys = [
      { t: 10, x: 0.2, y: 0.5, zoom: 1 },
      { t: 20, x: 0.8, y: 0.5, zoom: 2 },
    ];
    expect(cropAt([], 5, C)).toEqual(C);
    expect(cropAt(keys, 0, C).x).toBe(0.2);
    expect(cropAt(keys, 30, C).zoom).toBe(2);
    const mid = cropAt(keys, 15, C);
    expect(mid.x).toBeCloseTo(0.5);
    expect(cropAt(keys, 11, C).x - 0.2).toBeLessThan((0.8 - 0.2) * 0.1); // slow start (eased)
  });

  it("upserts near-time keys", () => {
    let k = upsertKey([], { t: 5, x: 0.1, y: 0.5, zoom: 1 });
    k = upsertKey(k, { t: 5.2, x: 0.9, y: 0.5, zoom: 1 });
    expect(k).toHaveLength(1);
    expect(k[0]).toMatchObject({ t: 5, x: 0.9 });
    k = upsertKey(k, { t: 2, x: 0.3, y: 0.5, zoom: 1 });
    expect(k.map((x) => x.t)).toEqual([2, 5]);
  });

  it("eases symmetric", () => {
    expect(easeInOut(0)).toBe(0);
    expect(easeInOut(0.5)).toBe(0.5);
    expect(easeInOut(1)).toBe(1);
  });
});

describe("crop rectangle", () => {
  it("is 9:16 of full height and clamped", () => {
    const r = cropRect(1920, 1080, { x: 0.5, y: 0.5, zoom: 1 });
    expect(r.h).toBe(1080);
    expect(r.w).toBeCloseTo(607.5);
    expect(r.x).toBeCloseTo((1920 - 607.5) / 2);
    expect(cropRect(1920, 1080, { x: 0, y: 0.5, zoom: 1 }).x).toBe(0);
    expect(cropRect(1920, 1080, { x: 1, y: 0.5, zoom: 1 }).x).toBeCloseTo(1920 - 607.5);
  });

  it("zoom shrinks the rect and allows vertical placement", () => {
    const r = cropRect(1920, 1080, { x: 0.5, y: 0, zoom: 2 });
    expect(r.h).toBe(540);
    expect(r.y).toBe(0);
    expect(centerFromLeft(r.x, r.w, 1920)).toBeCloseTo(0.5);
  });
});

describe("transitions and ranges", () => {
  it("fades at both ends", () => {
    expect(transitionAt("fade", 0, 0, 10).alpha).toBe(0);
    expect(transitionAt("fade", 5, 0, 10).alpha).toBe(1);
    expect(transitionAt("fade", 10, 0, 10).alpha).toBe(0);
    expect(transitionAt("zoom", 0, 0, 10).scale).toBeGreaterThan(1);
    expect(transitionAt("blur", 0, 0, 10).blur).toBeGreaterThan(0);
    expect(transitionAt("none", 0, 0, 10)).toEqual({ alpha: 1, scale: 1, blur: 0 });
  });

  it("normalises ranges", () => {
    expect(normalizeRange(20, 10, 100)).toEqual([10, 20]);
    expect(normalizeRange(0, 999, 1000)).toEqual([0, MAX_CLIP_SECONDS]);
    expect(normalizeRange(50, 50.2, 100)).toEqual([50, 51]);
    expect(normalizeRange(99.5, 99.6, 100)).toEqual([99, 100]);
  });

  it("computes even output sizes", () => {
    expect(outputSize(1920)).toEqual({ width: 1080, height: 1920 });
    expect(outputSize(1280)).toEqual({ width: 720, height: 1280 });
  });
});

describe("montage", () => {
  it("sums lengths, reorders and animates joins", async () => {
    const { montageLength, moveSegment, joinAt, transitionAt } = await import("./clip");
    expect(montageLength([{ start: 0, end: 5 }, { start: 10, end: 12.5 }])).toBe(7.5);
    expect(moveSegment(["a", "b", "c"], 0, 1)).toEqual(["b", "a", "c"]);
    expect(moveSegment(["a", "b"], 1, 1)).toEqual(["a", "b"]);
    expect(joinAt("fade", 0).prevAlpha).toBe(1);
    expect(joinAt("fade", 1).prevAlpha).toBe(0);
    expect(joinAt("none", 0).prevAlpha).toBe(0);
    expect(joinAt("dip", 0.25 * 0.5).black).toBeGreaterThan(0);
    expect(joinAt("zoom", 0).scale).toBeGreaterThan(1);
    // Inner edge of a montage fragment does not fade.
    expect(transitionAt("fade", 10, 10, 20, 0.45, { in: false, out: true }).alpha).toBe(1);
    expect(transitionAt("fade", 20, 10, 20, 0.45, { in: false, out: true }).alpha).toBe(0);
  });
});
