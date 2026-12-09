import { fireEvent, render, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { depthSrc, parallaxFrameSrc, parallaxPackSrc, parallaxThumbSrc, setDepthBase, setImageBase, setParallaxBase } from "../lib/img";
import {
  clearParallaxCache,
  computeStudioDepthBytes,
  coverUvScale,
  getCachedDepth,
  notifyDepthModelInstalled,
  onDepthModelInstalled,
  parseAnlpPack,
  probeDiskDepth,
  requestNeuralDepth,
} from "../lib/parallax";
import { ParallaxCover } from "./ParallaxCover";
import { PausedParallax } from "../player/PausedParallax";

afterEach(() => {
  setImageBase(null);
  setDepthBase(null);
  setParallaxBase(null);
  clearParallaxCache();
  vi.restoreAllMocks();
});

describe("parallax & depth URL routing", () => {
  it("derives cover pack, episode thumb and paused-frame endpoints from imageBase", () => {
    setImageBase("http://127.0.0.1:9123/tok/img?u=");
    expect(depthSrc("https://cover.imglib.info/a.jpg")).toBe(
      "http://127.0.0.1:9123/tok/depth?u=https%3A%2F%2Fcover.imglib.info%2Fa.jpg",
    );
    expect(parallaxPackSrc("//cover.mixlib.me/x.webp", { onlyCached: true, priority: "high", upscale: true, preferGpu: true, mode: "figure3d" })).toBe(
      "http://127.0.0.1:9123/tok/parallax?u=https%3A%2F%2Fcover.mixlib.me%2Fx.webp&only_cached=true&priority=high&upscale=true&prefer_gpu=true&mode=figure3d",
    );
    expect(parallaxThumbSrc(42, { onlyCached: true })).toBe(
      "http://127.0.0.1:9123/tok/parallax-thumb/42?only_cached=true",
    );
    expect(parallaxFrameSrc(true)).toBe("http://127.0.0.1:9123/tok/parallax-frame?prefer_gpu=true");
  });
});

describe(".anlp v5 compact binary pack parser", () => {
  it("unpacks valid v5 containers with multi-layer SceneDecision & EffectPreset header and rejects v4/truncated buffers", () => {
    const fg = new Uint8Array([1, 2, 3]);
    const dm = new Uint8Array([6, 7, 8, 9]);
    const total = 24 + fg.length + dm.length;
    const buf = new ArrayBuffer(total);
    const u8 = new Uint8Array(buf);
    const dv = new DataView(buf);
    // "ANLP", version=5, flags=3, mode_and_effect=(2<<4)|2 (CyberNeon + MultiCharacter), shift=170, focus=122, fov_tension=0
    u8.set([0x41, 0x4e, 0x4c, 0x50, 5, 3, (2 << 4) | 2, 170, 122, 0], 0);
    dv.setUint16(10, 300, true);
    dv.setUint16(12, 450, true);
    dv.setUint32(14, fg.length, true);
    dv.setUint32(18, dm.length, true);
    dv.setUint16(22, 0, true);
    u8.set(fg, 24);
    u8.set(dm, 24 + fg.length);

    const parsed = parseAnlpPack(buf);
    expect(parsed).not.toBeNull();
    expect(parsed?.sceneMode).toBe(2);
    expect(parsed?.effectPreset).toBe(2);
    expect(parsed?.fovDeg).toBe(42);
    expect(parsed?.width).toBe(300);
    expect(parsed?.height).toBe(450);
    expect(Array.from(parsed?.fgBytes ?? [])).toEqual([1, 2, 3]);
    expect(Array.from(parsed?.dmBytes ?? [])).toEqual([6, 7, 8, 9]);
    expect(parsed?.nmBytes).toBeNull();

    // Extended v5 pack with MoGe-2 FOV + tension nibbles + (Nx, Ny, CelLayer) normal chunk:
    const nm = new Uint8Array([10, 20, 30, 40, 50]);
    const extBuf = new ArrayBuffer(total + nm.length);
    const extU8 = new Uint8Array(extBuf);
    const extDv = new DataView(extBuf);
    extU8.set(u8, 0);
    extU8[5] = 3 | (1 << 3) | (1 << 5);
    extU8[9] = (8 << 4) | 12; // ~48 deg FOV + ~0.78 tension
    extDv.setUint16(22, nm.length, true);
    extU8.set(nm, total);
    const extParsed = parseAnlpPack(extBuf);
    expect(extParsed).not.toBeNull();
    expect(extParsed?.fovDeg).toBeCloseTo(48, 0);
    expect(extParsed?.tensionScale).toBeCloseTo(0.78, 1);
    expect(Array.from(extParsed?.nmBytes ?? [])).toEqual([10, 20, 30, 40, 50]);

    // Reject v4 buffer so older non-layered packs upgrade automatically:
    u8[4] = 4;
    expect(parseAnlpPack(buf)).toBeNull();
    u8[4] = 5;
    expect(parseAnlpPack(buf.slice(0, total - 1))).toBeNull();
  });
});

describe("studio depth & UV math", () => {
  it("places portrait foreground higher in center than top corners", () => {
    const buf = computeStudioDepthBytes(null, 24, 36);
    expect(buf[16 * 24 + 12]!).toBeGreaterThan(buf[0]! + 80);
  });

  it("matches CSS object-fit: cover aspect cropping", () => {
    const [sxWide, syWide] = coverUvScale(400, 300, 200, 300);
    expect(syWide).toBe(1);
    expect(sxWide).toBeCloseTo(0.5, 4);
  });
});

describe("session, disk & cooldown depth cache", () => {
  it("returns unavailable on 204 and applies cooldown on 422 without retrying", async () => {
    setImageBase("http://127.0.0.1:9123/tok/img?u=");
    const spy = vi
      .spyOn(globalThis, "fetch")
      .mockResolvedValueOnce(new Response(null, { status: 204 }))
      .mockResolvedValueOnce(new Response("err", { status: 422 }));

    const miss = await probeDiskDepth("https://cover.imglib.info/miss.jpg");
    expect(miss).toBeNull();
    expect(getCachedDepth("https://cover.imglib.info/miss.jpg")).toBeNull();

    const fail1 = await requestNeuralDepth("https://cover.imglib.info/bad.jpg", "high");
    const fail2 = await requestNeuralDepth("https://cover.imglib.info/bad.jpg", "high");
    expect(fail1.status).toBe("error");
    expect(fail2.status).toBe("error");
    expect(spy).toHaveBeenCalledTimes(2);

    const fn = vi.fn();
    const unsub = onDepthModelInstalled(fn);
    notifyDepthModelInstalled();
    expect(fn).toHaveBeenCalledTimes(1);
    unsub();
  });
});

describe("ParallaxCover", () => {
  it("renders the ordinary cover immediately without CORS cache split and upgrades seamlessly", async () => {
    setImageBase("http://127.0.0.1:9123/tok/img?u=");
    vi.spyOn(globalThis, "fetch").mockResolvedValue(new Response(null, { status: 204 }));

    const { container } = render(<ParallaxCover src="https://cover.imglib.info/poster.jpg" alt="Фрирен" className="hero-cover" eager />);
    const img = container.querySelector("img") as HTMLImageElement;
    expect(img).toBeInTheDocument();
    expect(img).toHaveAttribute("alt", "Фрирен");
    expect(img).not.toHaveAttribute("crossorigin");

    fireEvent.load(img);
    await waitFor(() => expect(container.querySelector(".parallax-canvas")).toBeInTheDocument());
  });
});

describe("PausedParallax black-screen guard", () => {
  it("never reveals .is-ready over the player until non-empty video pixels and WebGL frame paint succeed", () => {
    const video = document.createElement("video");
    const { container, rerender } = render(<PausedParallax video={video} playing={true} waiting={false} />);
    expect(container.querySelector(".p-paused-parallax")).toBeNull();

    rerender(<PausedParallax video={video} playing={false} waiting={false} />);
    const overlay = container.querySelector(".p-paused-parallax");
    expect(overlay).toBeInTheDocument();
    expect(overlay).not.toHaveClass("is-ready");
  });
});
