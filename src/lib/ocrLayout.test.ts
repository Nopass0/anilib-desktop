import { describe, expect, it } from "vitest";
import { captureSize, containBox, outlineShadow, placeCaption } from "./ocrLayout";

describe("containBox", () => {
  it("letterboxes a 16:9 video in a 4:3 container", () => {
    expect(containBox(800, 600, 1920, 1080)).toEqual({ left: 0, top: 75, width: 800, height: 450 });
  });
  it("pillarboxes a 4:3 video in a 16:9 container", () => {
    const b = containBox(1600, 900, 1440, 1080);
    expect(b.height).toBe(900);
    expect(b.left).toBe(200);
  });
  it("falls back to the container for unknown sizes", () => {
    expect(containBox(100, 50, 0, 0)).toEqual({ left: 0, top: 0, width: 100, height: 50 });
  });
});

describe("placeCaption", () => {
  const box = { left: 0, top: 0, width: 1280, height: 720 };
  it("puts the caption below when there is room", () => {
    const p = placeCaption({ x: 0.1, y: 0.1, w: 0.2, h: 0.05 }, 0.05, box);
    expect(p.side).toBe("below");
    expect(p.top).toBeGreaterThan(0.15 * 720);
  });
  it("goes above when the block is at the bottom", () => {
    expect(placeCaption({ x: 0.1, y: 0.9, w: 0.2, h: 0.08 }, 0.05, box).side).toBe("above");
  });
  it("uses the side for full-height blocks", () => {
    expect(placeCaption({ x: 0.1, y: 0.0, w: 0.2, h: 1 }, 0.05, box).side).toBe("right");
    expect(placeCaption({ x: 0.8, y: 0.0, w: 0.2, h: 1 }, 0.05, box).side).toBe("left");
  });
  it("clamps font size and keeps the caption inside the picture", () => {
    const p = placeCaption({ x: 0.95, y: 0.1, w: 0.04, h: 0.02 }, 0.5, box);
    expect(p.fontSize).toBe(34);
    expect(p.left + p.maxWidth).toBeLessThanOrEqual(1280);
    expect(placeCaption({ x: 0.1, y: 0.1, w: 0.1, h: 0.01 }, 0.001, box).fontSize).toBe(13);
  });
});

describe("helpers", () => {
  it("builds an outline shadow", () => {
    const s = outlineShadow("#000", 1);
    expect(s.split(",")).toHaveLength(8);
    expect(s).toContain("1px 1px 0 #000");
  });
  it("downscales capture size to even numbers", () => {
    expect(captureSize(1920, 1080, 1600)).toEqual({ width: 1600, height: 900 });
    expect(captureSize(1280, 720, 1600)).toEqual({ width: 1280, height: 720 });
    expect(captureSize(0, 0, 100)).toEqual({ width: 0, height: 0 });
  });
});
