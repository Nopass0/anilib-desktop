import { describe, expect, it } from "vitest";
import { distinctiveFrames, OpeningDetector, sigContrast, sigDistance, signatureFromRgba, SIG_LEN, type OpeningMark } from "./opening";

/** Deterministic pseudo-random fingerprint. */
function sig(seed: number): number[] {
  let x = seed * 9301 + 49297;
  return Array.from({ length: SIG_LEN }, () => {
    x = (x * 9301 + 49297) % 233280;
    return Math.floor((x / 233280) * 255);
  });
}

describe("fingerprints", () => {
  it("block-averages luma", () => {
    const w = 32;
    const h = 18;
    const px = new Uint8ClampedArray(w * h * 4);
    for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) px.set(x < 16 ? [255, 255, 255, 255] : [0, 0, 0, 255], (y * w + x) * 4);
    const s = signatureFromRgba(px, w, h);
    expect(s).toHaveLength(SIG_LEN);
    expect(s[0]).toBe(255);
    expect(s[15]).toBe(0);
  });

  it("ignores brightness offsets, detects different frames", () => {
    const a = sig(1);
    expect(sigDistance(a, a.map((v) => v + 10))).toBeLessThan(1);
    expect(sigDistance(a, sig(2))).toBeGreaterThan(30);
    expect(sigContrast(new Array(SIG_LEN).fill(0))).toBe(0);
  });

  it("drops flat and duplicate reference frames", () => {
    const f = distinctiveFrames([
      { dt: 0.6, sig: new Array(SIG_LEN).fill(3) },
      { dt: 1.6, sig: sig(1) },
      { dt: 3, sig: sig(1) },
      { dt: 5, sig: sig(2) },
    ]);
    expect(f.map((x) => x.dt)).toEqual([1.6, 5]);
  });
});

describe("detector", () => {
  const mark: OpeningMark = { length: 90, start: 60, episodeId: 1, frames: [{ dt: 1.6, sig: sig(1) }, { dt: 5, sig: sig(2) }] };

  it("fires when two reference frames agree on the start", () => {
    const d = new OpeningDetector(mark);
    expect(d.feed(10, sig(9))).toBeNull();
    expect(d.feed(31.6, sig(1))).toBeNull(); // start = 30
    expect(d.feed(35.1, sig(2))).toBeCloseTo(120.1); // start ≈ 30.1 → 30.1 + 90
    expect(d.fired).toBe(true);
    expect(d.feed(40, sig(1))).toBeNull();
  });

  it("does not fire on inconsistent matches", () => {
    const d = new OpeningDetector(mark);
    d.feed(31.6, sig(1));
    expect(d.feed(50, sig(2))).toBeNull();
  });

  it("trusts a single very close match when only one reference exists", () => {
    const d = new OpeningDetector({ ...mark, frames: [{ dt: 1, sig: sig(3) }] });
    expect(d.feed(11, sig(3).map((v) => v + 2))).toBe(100);
  });
});
