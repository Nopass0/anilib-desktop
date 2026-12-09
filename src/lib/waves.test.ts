import { describe, expect, it } from "vitest";
import { bandProgress, envelope, makeBands, rgba, sampleStrand, strandAlpha, strandY, WAVE_PALETTES } from "./waves";

describe("silk waves", () => {
  it("creates one band per palette entry with staggered cycles", () => {
    const bands = makeBands("dark", 0.7);
    expect(bands).toHaveLength(WAVE_PALETTES["dark"]?.length ?? -1);
    expect(new Set(bands.map((b) => b.offset)).size).toBe(bands.length);
  });

  it("eye-care bands are slower and dimmer", () => {
    const dark = makeBands("dark", 1)[0]!;
    const eye = makeBands("eyecare", 1)[0]!;
    expect(eye.period).toBeGreaterThan(dark.period);
    expect(eye.opacity).toBeLessThan(dark.opacity);
  });

  it("clamps intensity", () => {
    expect(makeBands("warm", 5)[0]!.amplitude).toBe(makeBands("warm", 1)[0]!.amplitude);
    expect(makeBands("warm", -1)[0]!.opacity).toBe(makeBands("warm", 0)[0]!.opacity);
  });

  it("progress cycles in [0,1) and envelope fades in/out", () => {
    const b = makeBands("dark", 1)[0]!;
    for (const t of [0, 3.3, 100, 1e5]) {
      const p = bandProgress(b, t);
      expect(p).toBeGreaterThanOrEqual(0);
      expect(p).toBeLessThan(1);
    }
    expect(envelope(0)).toBe(0);
    expect(envelope(0.3)).toBe(1);
    expect(envelope(0.999)).toBeLessThan(0.01);
  });

  it("bands flow downward from the title bar over a cycle", () => {
    const b = { ...makeBands("dark", 1)[0]!, offset: 0, amplitude: 0 };
    const mid = Math.floor(b.strands / 2);
    const early = strandY(b, mid, 0, b.period * 0.05, 1000, 44);
    const late = strandY(b, mid, 0, b.period * 0.8, 1000, 44);
    expect(early).toBeGreaterThan(44);
    expect(late).toBeGreaterThan(early);
    expect(late).toBeLessThanOrEqual(b.reach * 1000 + b.spread);
  });

  it("strands spread out as the band descends; middle strand is brightest", () => {
    const b = { ...makeBands("dark", 1)[0]!, offset: 0, amplitude: 0 };
    const gap = (t: number): number => strandY(b, b.strands - 1, 0, t, 1000) - strandY(b, 0, 0, t, 1000);
    expect(gap(b.period * 0.7)).toBeGreaterThan(gap(b.period * 0.05));
    const p = 0.4;
    expect(strandAlpha(b, Math.floor(b.strands / 2), p)).toBeGreaterThan(strandAlpha(b, 0, p));
  });

  it("samples the whole width", () => {
    const pts = sampleStrand(makeBands("dark", 1)[0]!, 0, 500, 400, 0, 50);
    expect(pts[0]![0]).toBe(0);
    expect(pts[pts.length - 1]![0]).toBe(500);
    expect(pts).toHaveLength(11);
  });

  it("converts hex to clamped rgba", () => {
    expect(rgba("#ff8000", 0.5)).toBe("rgba(255,128,0,0.5)");
    expect(rgba("nope", 2)).toBe("rgba(255,255,255,1)");
  });
});
