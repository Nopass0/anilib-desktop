/**
 * Multi-Architecture 3D Anime Scene & Figure Engine:
 * Implements 4 specialized GPU 3D rendering pipelines selectable in Settings (plus classic 2.5D):
 * 1. `"moge3d"` (Microsoft MoGe-2 Metric 3D Point Cloud): FOV-calibrated pinhole 3D unprojection +
 *    neural `(Nx, Ny, Nz)` normal shading + MoGe boundary discontinuity discard onto 3D backdrop shell.
 * 2. `"gsplat3d"` (Flash3D Multi-Layer 3D Gaussian Splatting): Dual-layer anisotropic 3D Gaussian
 *    Splats — Layer 0 spatially offset background Gaussians behind silhouettes + Layer 1 surface-aligned
 *    EWA foreground Gaussians with hardware Z-prepass visibility splatting.
 * 3. `"figure3d"` (TripoSR / Anime 3D Character Figure Diorama): Detaches the hero character via
 *    `CharacterMatte` + Triplane NeRF relief into a sculpted 3D figurine with side-extrusion bevel
 *    and dynamic 3D drop-shadow cast onto a recessed diorama stage.
 * 4. `"combo3d"` (MoGe-2 + 3DGS + Anime Normal Rim-Light): Combines Flash3D background Gaussians,
 *    MoGe-2 metric 3D geometry, and cursor-tracked anime Fresnel rim-light + hair specular sheen!
 *
 * @module lib/parallax
 */
import { normalizeRemoteUrl, parallaxFrameSrc, parallaxPackSrc, parallaxThumbSrc } from "./img";
import type { ParallaxRenderMode } from "./types";

// ───────────────────────────── Types & `.anlp` v3 Extended Header ─────────────────────────────

export type DepthKind = "neural" | "studio";
export type DepthPriority = "high" | "low";
export type SceneMode = 0 | 1 | 2 | 3 | 4;
/** AI-selected visual effect preset (`0` = CleanMultiplane, `1` = WarmSakura, `2` = CyberNeon, `3` = HoloFoil, `4` = CinematicDiorama). */
export type EffectPreset = 0 | 1 | 2 | 3 | 4;

export type NeuralFetchOutcome =
  | { status: "ok"; record: DepthRecord }
  | { status: "unavailable" }
  | { status: "error" };

/** Decoded 3D scene bundle ready for GPU upload across all 4 3D modes + multi-layer 2.5D. */
export interface DepthRecord {
  /** Single-channel multi-plateau depth texture (`0` = far, `255` = near). */
  depthMap: CanvasImageSource;
  /** `(R = Nx, G = Ny, B = ValleyLockedCelLayer)` 3D normal & 4-cel multiplane layer map. */
  normalMap: CanvasImageSource | null;
  /** Optional `2×` `realesr-animevideov3` upscaled foreground layer (`null` = use CORS bitmap). */
  fgSource: CanvasImageSource | null;
  fgWidth: number;
  fgHeight: number;
  width: number;
  height: number;
  kind: DepthKind;
  upscaled: boolean;
  hasMogeNormals: boolean;
  hasTripoFigure: boolean;
  /** Vertical camera field-of-view in degrees (`20°..76°`; default `42°`). */
  fovDeg: number;
  /** Scene category (`0` = FlatGraphic like AKIRA, `1` = CloseUpFace, `2` = MultiCharacter, `3` = Hero, `4` = Wide). */
  sceneMode: SceneMode;
  /** Per-image AI visual effect preset (`0..4`). */
  effectPreset: EffectPreset;
  /** Per-image adaptive shift multiplier (`0.15 .. 1.15`). */
  shiftScale: number;
  /** Per-image optimal focal depth (`0.25 .. 0.65`) kept stationary during rotation. */
  focusDepth: number;
  /** Per-image AI-recommended spring tension (`0.15 .. 0.95`). */
  tensionScale: number;
  version: number;
}

export interface ParallaxRenderParams {
  key: string;
  target: HTMLCanvasElement;
  colorImg: CanvasImageSource;
  colorWidth: number;
  colorHeight: number;
  depth: DepthRecord;
  pointerX: number;
  pointerY: number;
  engage: number;
  shiftPx: number;
  intensity: number;
  sharpen?: boolean;
  fit?: "cover" | "contain";
  mode?: ParallaxRenderMode;
  tension?: number;
  autoEffects?: boolean;
}

export interface UnpackedAnlp {
  flags: number;
  sceneMode: SceneMode;
  effectPreset: EffectPreset;
  shiftScale: number;
  focusDepth: number;
  fovDeg: number;
  tensionScale: number;
  width: number;
  height: number;
  fgBytes: Uint8Array | null;
  dmBytes: Uint8Array;
  nmBytes: Uint8Array | null;
}

const PACK_VERSION = 5;
const PACK_HEADER_LEN = 24;
const FLAG_NEURAL_UPSCALE = 1 << 1;
const FLAG_MOGE_NORMALS = 1 << 3;
const FLAG_TRIPOSR_FIGURE = 1 << 4;

const MAX_MEMORY_ENTRIES = 240;
const MAX_BITMAP_ENTRIES = 140;
const MAX_GPU_TEXTURES = 96;
const LOW_CONCURRENCY = 3;
const FAILURE_COOLDOWN_MS = 30_000;
const STUDIO_W = 96;
const STUDIO_H = 144;

// ───────────────────────────── `.anlp` Binary Parser ─────────────────────────────

/**
 * Parses and validates a `.anlp` v5 binary container (`24-byte` header + `[fg?][dm][nm?]`).
 */
export function parseAnlpPack(buf: ArrayBuffer): UnpackedAnlp | null {
  if (buf.byteLength < PACK_HEADER_LEN) return null;
  const u8 = new Uint8Array(buf);
  if (u8[0] !== 0x41 || u8[1] !== 0x4e || u8[2] !== 0x4c || u8[3] !== 0x50 || u8[4] !== PACK_VERSION) {
    return null;
  }
  const view = new DataView(buf);
  const flags = u8[5]!;
  const rawMode = Math.min(4, u8[6]! & 0x0f) as SceneMode;
  const effectPreset = Math.min(4, u8[6]! >> 4) as EffectPreset;
  const shiftScale = Math.max(0.15, (u8[7]! / 255) * 1.2);
  const focusDepth = Math.min(0.7, Math.max(0.25, u8[8]! / 255));
  const fovNib = u8[9]! >> 4;
  const tensionNib = u8[9]! & 0x0f;
  const fovDeg = fovNib > 0 ? 20 + ((fovNib - 1) / 14) * 56 : 42;
  const tensionScale = tensionNib > 0 ? 0.15 + ((tensionNib - 1) / 14) * 0.8 : 0.55;
  const width = view.getUint16(10, true);
  const height = view.getUint16(12, true);
  const fgLen = view.getUint32(14, true);
  const dmLen = view.getUint32(18, true);
  const nmLen = view.getUint16(22, true);
  if (dmLen === 0 || PACK_HEADER_LEN + fgLen + dmLen + nmLen !== buf.byteLength) {
    return null;
  }
  let pos = PACK_HEADER_LEN;
  const fgBytes = fgLen > 0 ? u8.subarray(pos, pos + fgLen) : null;
  pos += fgLen;
  const dmBytes = u8.subarray(pos, pos + dmLen);
  pos += dmLen;
  const nmBytes = nmLen > 0 ? u8.subarray(pos, pos + nmLen) : null;
  return {
    flags,
    sceneMode: rawMode,
    effectPreset,
    shiftScale,
    focusDepth,
    fovDeg,
    tensionScale,
    width,
    height,
    fgBytes,
    dmBytes,
    nmBytes,
  };
}

async function decodeImageBytes(bytes: Uint8Array, mime: string): Promise<{ source: CanvasImageSource; w: number; h: number } | null> {
  const copy = new Uint8Array(bytes.byteLength);
  copy.set(bytes);
  const blob = new Blob([copy], { type: mime });
  if (typeof createImageBitmap === "function") {
    try {
      const bmp = await createImageBitmap(blob, { premultiplyAlpha: "none" });
      return { source: bmp, w: bmp.width, h: bmp.height };
    } catch {
      /* fallback */
    }
  }
  return new Promise((resolve) => {
    const url = URL.createObjectURL(blob);
    const img = new Image();
    img.onload = () => {
      URL.revokeObjectURL(url);
      resolve({ source: img, w: img.naturalWidth || STUDIO_W, h: img.naturalHeight || STUDIO_H });
    };
    img.onerror = () => {
      URL.revokeObjectURL(url);
      resolve(null);
    };
    img.src = url;
  });
}

let versionCounter = 1;

async function decodeAnlpRecord(buf: ArrayBuffer): Promise<DepthRecord | null> {
  const parsed = parseAnlpPack(buf);
  if (!parsed) return null;

  const [fg, dm, nm] = await Promise.all([
    parsed.fgBytes ? decodeImageBytes(parsed.fgBytes, "image/jpeg") : Promise.resolve(null),
    decodeImageBytes(parsed.dmBytes, "image/png"),
    parsed.nmBytes ? decodeImageBytes(parsed.nmBytes, "image/jpeg") : Promise.resolve(null),
  ]);
  if (!dm) return null;

  return {
    depthMap: dm.source,
    normalMap: nm?.source ?? null,
    fgSource: fg?.source ?? null,
    fgWidth: fg?.w ?? parsed.width,
    fgHeight: fg?.h ?? parsed.height,
    width: dm.w,
    height: dm.h,
    kind: "neural",
    upscaled: (parsed.flags & FLAG_NEURAL_UPSCALE) !== 0,
    hasMogeNormals: (parsed.flags & FLAG_MOGE_NORMALS) !== 0,
    hasTripoFigure: (parsed.flags & FLAG_TRIPOSR_FIGURE) !== 0,
    fovDeg: parsed.fovDeg,
    sceneMode: parsed.sceneMode,
    effectPreset: parsed.effectPreset,
    shiftScale: parsed.shiftScale,
    focusDepth: parsed.focusDepth,
    tensionScale: parsed.tensionScale,
    version: ++versionCounter,
  };
}

// ───────────────────────────── CORS-Clean Color Bitmap Loader ─────────────────────────────

export interface ColorBitmapEntry {
  source: CanvasImageSource;
  width: number;
  height: number;
}

const bitmapCache = new Map<string, ColorBitmapEntry>();
const bitmapInflight = new Map<string, Promise<ColorBitmapEntry | null>>();

export function loadCorsColorBitmap(url: string): Promise<ColorBitmapEntry | null> {
  if (!url || typeof fetch !== "function" || isJsdom()) return Promise.resolve(null);
  const hit = bitmapCache.get(url);
  if (hit) {
    bitmapCache.delete(url);
    bitmapCache.set(url, hit);
    return Promise.resolve(hit);
  }
  const inflight = bitmapInflight.get(url);
  if (inflight) return inflight;

  const p = fetch(url)
    .then(async (res) => {
      if (!res.ok) return null;
      const blob = await res.blob();
      if (!blob.size) return null;
      const decoded = await decodeImageBytes(new Uint8Array(await blob.arrayBuffer()), blob.type || "image/jpeg");
      if (!decoded) return null;
      const entry: ColorBitmapEntry = { source: decoded.source, width: decoded.w, height: decoded.h };
      bitmapCache.set(url, entry);
      while (bitmapCache.size > MAX_BITMAP_ENTRIES) {
        const oldest = bitmapCache.keys().next().value;
        if (oldest === undefined) break;
        bitmapCache.delete(oldest);
      }
      return entry;
    })
    .catch(() => null)
    .finally(() => {
      bitmapInflight.delete(url);
    });

  bitmapInflight.set(url, p);
  return p;
}

// ───────────────────────────── Session Cache & Priority Queue ─────────────────────────────

const memoryCache = new Map<string, DepthRecord>();
const inflightNeural = new Map<string, Promise<NeuralFetchOutcome>>();
const failedUntil = new Map<string, number>();

interface QueuedJob {
  cacheKey: string;
  endpoint: string;
  resolve: (r: NeuralFetchOutcome) => void;
}
const lowQueue: QueuedJob[] = [];
let lowActive = 0;
let lowTimer = 0;
const upgradeListeners = new Set<() => void>();

export function parallaxKey(rawUrl: string | null | undefined, thumbEpisodeId?: number): string {
  if (thumbEpisodeId && thumbEpisodeId > 0) return `thumb:${thumbEpisodeId}`;
  return normalizeRemoteUrl(rawUrl);
}

let isUpscalerKnownInstalled = false;
let isMogeKnownInstalled = false;
let isTriposrKnownInstalled = false;

export function setUpscalerInstalledHint(installed: boolean): void {
  isUpscalerKnownInstalled = installed;
}

export function setAdvanced3DInstalledHints(moge: boolean, triposr: boolean): void {
  isMogeKnownInstalled = moge;
  isTriposrKnownInstalled = triposr;
}

export function getCachedDepth(
  key: string | null | undefined,
  requireNeural = false,
  wantUpscale = false,
  wantFigure3d = false,
): DepthRecord | null {
  if (!key) return null;
  const hit = memoryCache.get(key);
  if (!hit) return null;
  if (requireNeural && hit.kind !== "neural") return null;
  if (wantUpscale && hit.kind === "neural" && !hit.upscaled && isUpscalerKnownInstalled) return null;
  if (hit.kind === "neural" && isMogeKnownInstalled && !hit.hasMogeNormals) return null;
  if (wantFigure3d && hit.kind === "neural" && isTriposrKnownInstalled && !hit.hasTripoFigure) return null;
  memoryCache.delete(key);
  memoryCache.set(key, hit);
  return hit;
}

function putCachedDepth(key: string, record: DepthRecord): DepthRecord {
  memoryCache.delete(key);
  memoryCache.set(key, record);
  while (memoryCache.size > MAX_MEMORY_ENTRIES) {
    const oldest = memoryCache.keys().next().value;
    if (oldest === undefined) break;
    memoryCache.delete(oldest);
  }
  return record;
}

export function notifyDepthModelInstalled(): void {
  failedUntil.clear();
  memoryCache.clear();
  for (const fn of upgradeListeners) fn();
}

export function onDepthModelInstalled(listener: () => void): () => void {
  upgradeListeners.add(listener);
  return () => {
    upgradeListeners.delete(listener);
  };
}

export function clearParallaxCache(): void {
  memoryCache.clear();
  bitmapCache.clear();
  inflightNeural.clear();
  failedUntil.clear();
  lowQueue.length = 0;
  isUpscalerKnownInstalled = false;
  isMogeKnownInstalled = false;
  isTriposrKnownInstalled = false;
}

async function fetchPackEndpoint(endpoint: string): Promise<NeuralFetchOutcome> {
  if (!endpoint || typeof fetch !== "function") return { status: "unavailable" };
  try {
    const res = await fetch(endpoint);
    if (res.status === 204) return { status: "unavailable" };
    if (res.status !== 200) return { status: "error" };
    const buf = await res.arrayBuffer();
    if (!buf.byteLength) return { status: "error" };
    const rec = await decodeAnlpRecord(buf);
    return rec ? { status: "ok", record: rec } : { status: "error" };
  } catch {
    return { status: "error" };
  }
}

export interface RequestPackOptions {
  thumbEpisodeId?: number;
  upscale?: boolean;
  preferGpu?: boolean;
  mode?: ParallaxRenderMode;
}

function buildPackUrl(rawUrl: string, priority: DepthPriority | undefined, onlyCached: boolean, opts?: RequestPackOptions): string {
  const routeOpts = {
    onlyCached,
    priority,
    upscale: opts?.upscale ?? true,
    preferGpu: opts?.preferGpu ?? true,
    mode: opts?.mode === "figure3d" && priority === "high" ? "figure3d" : undefined,
  };
  if (opts?.thumbEpisodeId && opts.thumbEpisodeId > 0) {
    return parallaxThumbSrc(opts.thumbEpisodeId, routeOpts);
  }
  return parallaxPackSrc(rawUrl, routeOpts);
}

export async function probeDiskDepth(rawUrl: string, opts?: RequestPackOptions): Promise<DepthRecord | null> {
  const key = parallaxKey(rawUrl, opts?.thumbEpisodeId);
  if (!key) return null;
  const mem = getCachedDepth(key, true, opts?.upscale, false);
  if (mem) return mem;
  const endpoint = buildPackUrl(rawUrl, undefined, true, opts);
  if (!endpoint) return null;
  const out = await fetchPackEndpoint(endpoint);
  return out.status === "ok" ? putCachedDepth(key, out.record) : null;
}

function pumpLowQueue(): void {
  while (lowActive < LOW_CONCURRENCY && lowQueue.length > 0) {
    const next = lowQueue.shift()!;
    const mem = getCachedDepth(next.cacheKey, true);
    if (mem) {
      next.resolve({ status: "ok", record: mem });
      continue;
    }
    const exp = failedUntil.get(next.cacheKey);
    if (exp !== undefined && Date.now() < exp) {
      next.resolve({ status: "error" });
      continue;
    }

    lowActive++;
    const task = fetchPackEndpoint(next.endpoint)
      .then((out) => {
        if (out.status === "ok") putCachedDepth(next.cacheKey, out.record);
        else if (out.status === "error") failedUntil.set(next.cacheKey, Date.now() + FAILURE_COOLDOWN_MS);
        next.resolve(out);
        return out;
      })
      .finally(() => {
        inflightNeural.delete(next.cacheKey);
        lowActive--;
        pumpLowQueue();
      });
    inflightNeural.set(next.cacheKey, task);
  }
}

function scheduleLowQueue(): void {
  if (typeof window === "undefined" || isJsdom()) {
    pumpLowQueue();
    return;
  }
  if (lowTimer) return;
  lowTimer = window.setTimeout(() => {
    lowTimer = 0;
    pumpLowQueue();
  }, 80);
}

export function requestNeuralDepth(rawUrl: string, priority: DepthPriority, opts?: RequestPackOptions): Promise<NeuralFetchOutcome> {
  const key = parallaxKey(rawUrl, opts?.thumbEpisodeId);
  if (!key) return Promise.resolve({ status: "unavailable" });

  const wantFig = priority === "high" && opts?.mode === "figure3d";
  const mem = getCachedDepth(key, true, opts?.upscale, wantFig);
  if (mem) return Promise.resolve({ status: "ok", record: mem });

  const exp = failedUntil.get(key);
  if (exp !== undefined) {
    if (Date.now() < exp) return Promise.resolve({ status: "error" });
    failedUntil.delete(key);
  }

  const endpoint = buildPackUrl(rawUrl, priority, false, opts);
  if (!endpoint) return Promise.resolve({ status: "unavailable" });

  const inflightKey = wantFig ? `${key}:fig` : key;

  if (priority === "high") {
    const queuedIdx = lowQueue.findIndex((item) => item.cacheKey === key);
    const waiters: Array<(r: NeuralFetchOutcome) => void> = [];
    if (queuedIdx >= 0) {
      waiters.push(lowQueue[queuedIdx]!.resolve);
      lowQueue.splice(queuedIdx, 1);
    }
    const existing = inflightNeural.get(inflightKey);
    if (existing) return existing;

    const task = fetchPackEndpoint(endpoint)
      .then((out) => {
        if (out.status === "ok") putCachedDepth(key, out.record);
        else if (out.status === "error") failedUntil.set(key, Date.now() + FAILURE_COOLDOWN_MS);
        for (const w of waiters) w(out);
        return out;
      })
      .finally(() => {
        inflightNeural.delete(inflightKey);
      });
    inflightNeural.set(inflightKey, task);
    return task;
  }

  const existing = inflightNeural.get(key);
  if (existing) return existing;

  return new Promise<NeuralFetchOutcome>((resolve) => {
    const dup = lowQueue.find((item) => item.cacheKey === key);
    if (dup) {
      const prev = dup.resolve;
      dup.resolve = (r) => {
        prev(r);
        resolve(r);
      };
      return;
    }
    lowQueue.push({ cacheKey: key, endpoint, resolve });
    scheduleLowQueue();
  });
}

export async function requestPausedFramePack(jpegBytes: Uint8Array, preferGpu = true): Promise<DepthRecord | null> {
  const endpoint = parallaxFrameSrc(preferGpu);
  if (!endpoint || typeof fetch !== "function") return null;
  try {
    const copy = new Uint8Array(jpegBytes.byteLength);
    copy.set(jpegBytes);
    const res = await fetch(endpoint, {
      method: "POST",
      headers: { "Content-Type": "image/jpeg" },
      body: new Blob([copy], { type: "image/jpeg" }),
    });
    if (res.status !== 200) return null;
    const buf = await res.arrayBuffer();
    return await decodeAnlpRecord(buf);
  } catch {
    return null;
  }
}

// ───────────────────────────── Studio Relief + Normal/Matte Fallback ─────────────────────────────

function isJsdom(): boolean {
  return typeof navigator !== "undefined" && /jsdom/i.test(navigator.userAgent);
}

export function computeStudioDepthBytes(rgba: Uint8ClampedArray | null, w: number, h: number): Uint8ClampedArray {
  const out = new Uint8ClampedArray(w * h);
  const hasPixels = rgba !== null && rgba.length >= w * h * 4;

  for (let y = 0; y < h; y++) {
    const ny = (y + 0.5) / h;
    const dy = (ny - 0.46) / 0.56;
    const ground = Math.pow(ny, 1.6) * 0.24;

    for (let x = 0; x < w; x++) {
      const nx = (x + 0.5) / w;
      const dx = (nx - 0.5) / 0.48;
      const r2 = dx * dx + dy * dy;
      const dome = Math.max(0, 1 - r2 * 0.72);
      const smoothDome = dome * dome * (3 - 2 * dome);

      let salience = 0;
      if (hasPixels) {
        const idx = (y * w + x) * 4;
        const r = rgba[idx]! / 255;
        const g = rgba[idx + 1]! / 255;
        const b = rgba[idx + 2]! / 255;
        const maxC = Math.max(r, g, b);
        const minC = Math.min(r, g, b);
        const sat = maxC > 0.02 ? (maxC - minC) / maxC : 0;
        const lum = 0.299 * r + 0.587 * g + 0.114 * b;
        salience = (sat * 0.55 + (1 - Math.abs(lum - 0.58)) * 0.45) * (0.35 + 0.65 * smoothDome) * 0.18;
      }

      const depth = Math.min(1, Math.max(0, smoothDome * 0.58 + ground + salience));
      out[y * w + x] = Math.round(depth * 255);
    }
  }
  return out;
}

function buildFallbackNormalCanvas(gray: Uint8ClampedArray, w: number, h: number): HTMLCanvasElement | null {
  if (typeof document === "undefined") return null;
  const nmCanvas = document.createElement("canvas");
  nmCanvas.width = w;
  nmCanvas.height = h;
  const ctx = nmCanvas.getContext("2d");
  if (!ctx) return null;
  const img = ctx.createImageData(w, h);
  for (let y = 0; y < h; y++) {
    const yu = Math.max(0, y - 1);
    const yb = Math.min(h - 1, y + 1);
    for (let x = 0; x < w; x++) {
      const xl = Math.max(0, x - 1);
      const xr = Math.min(w - 1, x + 1);
      const i = y * w + x;
      const dx = (gray[y * w + xr]! - gray[y * w + xl]!) / 255;
      const dy = (gray[yb * w + x]! - gray[yu * w + x]!) / 255;
      const nx = Math.max(-0.95, Math.min(0.95, -dx * 3.0));
      const ny = Math.max(-0.95, Math.min(0.95, dy * 3.0));
      const matte = Math.max(0, Math.min(1, (gray[i]! / 255 - 0.34) / 0.28));
      const p = i * 4;
      img.data[p] = Math.round((nx * 0.5 + 0.5) * 255);
      img.data[p + 1] = Math.round((ny * 0.5 + 0.5) * 255);
      img.data[p + 2] = Math.round(matte * 255);
      img.data[p + 3] = 255;
    }
  }
  ctx.putImageData(img, 0, 0);
  return nmCanvas;
}

export function getOrCreateStudioDepth(key: string, colorSource?: CanvasImageSource | null): DepthRecord | null {
  const existing = getCachedDepth(key, false);
  if (existing) return existing;
  if (typeof document === "undefined" || isJsdom()) return null;

  const canvas = document.createElement("canvas");
  canvas.width = STUDIO_W;
  canvas.height = STUDIO_H;
  const ctx = canvas.getContext("2d", { willReadFrequently: true });
  if (!ctx) return null;

  let sampled: Uint8ClampedArray | null = null;
  if (colorSource) {
    try {
      ctx.drawImage(colorSource, 0, 0, STUDIO_W, STUDIO_H);
      sampled = ctx.getImageData(0, 0, STUDIO_W, STUDIO_H).data;
    } catch {
      sampled = null;
    }
  }

  const gray = computeStudioDepthBytes(sampled, STUDIO_W, STUDIO_H);
  const imgData = ctx.createImageData(STUDIO_W, STUDIO_H);
  for (let i = 0; i < gray.length; i++) {
    const v = gray[i]!;
    const p = i * 4;
    imgData.data[p] = v;
    imgData.data[p + 1] = v;
    imgData.data[p + 2] = v;
    imgData.data[p + 3] = 255;
  }
  ctx.putImageData(imgData, 0, 0);

  const rec: DepthRecord = {
    depthMap: canvas,
    normalMap: buildFallbackNormalCanvas(gray, STUDIO_W, STUDIO_H),
    fgSource: null,
    fgWidth: STUDIO_W,
    fgHeight: STUDIO_H,
    width: STUDIO_W,
    height: STUDIO_H,
    kind: "studio",
    upscaled: false,
    hasMogeNormals: false,
    hasTripoFigure: false,
    fovDeg: 42,
    sceneMode: 3,
    effectPreset: 0,
    shiftScale: 0.65,
    focusDepth: 0.46,
    tensionScale: 0.55,
    version: ++versionCounter,
  };
  return key ? putCachedDepth(key, rec) : rec;
}

// ───────────────────────────── Centralized Global Mouse Director ─────────────────────────────

export interface MountedParallaxTarget {
  el: HTMLElement;
  inView: boolean;
  onFrame: (pointerX: number, pointerY: number, engage: number) => void;
  cx: number;
  cy: number;
  cw: number;
  ch: number;
  curX: number;
  curY: number;
  velX: number;
  velY: number;
  tension: number;
  autoMotion: boolean;
  phase: number;
  curEngage: number;
  intro: number;
}

const mountedTargets = new Set<MountedParallaxTarget>();
let directorInstalled = false;
let directorRaf = 0;
let rectsDirty = true;
let targetSeed = 0;

let cursorClientX: number | null = null;
let cursorClientY: number | null = null;
let lastPointerMoveAt = 0;

function refreshTargetRects(): void {
  if (!rectsDirty) return;
  rectsDirty = false;
  for (const t of mountedTargets) {
    if (!t.inView) continue;
    const r = t.el.getBoundingClientRect();
    t.cw = Math.max(1, r.width);
    t.ch = Math.max(1, r.height);
    t.cx = r.left + t.cw * 0.5;
    t.cy = r.top + t.ch * 0.5;
  }
}

function scheduleDirector(): void {
  if (directorRaf || typeof window === "undefined") return;
  directorRaf = window.requestAnimationFrame(stepDirector);
}

function stepDirector(): void {
  directorRaf = 0;
  if (mountedTargets.size === 0) return;

  refreshTargetRects();

  const vw = Math.max(1, window.innerWidth || 1280);
  const vh = Math.max(1, window.innerHeight || 720);
  const hasCursor = cursorClientX !== null && cursorClientY !== null;
  const globalX = hasCursor ? cursorClientX! / vw - 0.5 : 0;
  const globalY = hasCursor ? cursorClientY! / vh - 0.5 : 0;
  const now = typeof performance !== "undefined" ? performance.now() : Date.now();
  const tSec = now * 0.001;
  const idleSec = hasCursor && lastPointerMoveAt > 0 ? Math.max(0, (now - lastPointerMoveAt) * 0.001) : 999;
  const pointerWeight = hasCursor ? (idleSec <= 1.8 ? 1 : Math.max(0, 1 - (idleSec - 1.8) / 1.4)) : 0;

  let keepRunning = false;

  for (const t of mountedTargets) {
    if (!t.inView) continue;

    let pointerX = 0;
    let pointerY = 0;
    let pointerEngage = 0;

    if (hasCursor) {
      const relX = (cursorClientX! - t.cx) / Math.max(140, t.cw);
      const relY = (cursorClientY! - t.cy) / Math.max(180, t.ch);
      const dist = Math.hypot(relX, relY);

      const proximity = Math.max(0, 1 - dist / 2.6);
      const localX = Math.max(-0.5, Math.min(0.5, relX * 0.8));
      const localY = Math.max(-0.5, Math.min(0.5, relY * 0.8));

      pointerX = globalX * (0.80 - 0.34 * proximity) + localX * (0.52 * proximity);
      pointerY = globalY * (0.80 - 0.34 * proximity) + localY * (0.52 * proximity);
      pointerEngage = 0.76 + 0.24 * proximity;
    }

    let targetX = pointerX * pointerWeight;
    let targetY = pointerY * pointerWeight;
    let targetEngage = pointerEngage * pointerWeight;

    if (t.autoMotion) {
      // Gentle Lissajous ambient breathing orbit when cursor is absent or idle (> 1.8s):
      const autoX = Math.sin(tSec * 0.62 + t.phase) * 0.30 + Math.sin(tSec * 0.27 + t.phase * 1.7) * 0.10;
      const autoY = Math.cos(tSec * 0.45 + t.phase * 1.3) * 0.20;
      const autoWeight = 1 - pointerWeight;
      targetX = pointerX * pointerWeight + autoX * autoWeight;
      targetY = pointerY * pointerWeight + autoY * autoWeight;
      targetEngage = Math.max(pointerEngage * pointerWeight, 0.78 * autoWeight);
      keepRunning = true;
    }

    if (t.intro < 1) {
      t.intro = Math.min(1, t.intro + 0.055);
      keepRunning = true;
    }

    // 2nd-order Hooke spring-damper physics tailored by per-image / user `tension` (0 = plush silk, 1 = snappy elastic):
    const tNorm = Math.max(0, Math.min(1, t.tension));
    const stiffness = 0.08 + tNorm * 0.19;
    const damping = 0.72 - tNorm * 0.05;
    t.velX = (t.velX + (targetX - t.curX) * stiffness) * damping;
    t.velY = (t.velY + (targetY - t.curY) * stiffness) * damping;
    t.curX += t.velX;
    t.curY += t.velY;
    t.curEngage += (targetEngage * t.intro - t.curEngage) * (0.12 + tNorm * 0.10);

    t.onFrame(t.curX, t.curY, t.curEngage);

    if (
      Math.abs(targetX - t.curX) > 0.0006 ||
      Math.abs(targetY - t.curY) > 0.0006 ||
      Math.abs(t.velX) > 0.0004 ||
      Math.abs(t.velY) > 0.0004 ||
      Math.abs(targetEngage * t.intro - t.curEngage) > 0.001
    ) {
      keepRunning = true;
    }
  }

  if (keepRunning) scheduleDirector();
}

function ensureDirectorListeners(): void {
  if (directorInstalled || typeof window === "undefined") return;
  directorInstalled = true;

  window.addEventListener(
    "pointermove",
    (e: PointerEvent) => {
      cursorClientX = e.clientX;
      cursorClientY = e.clientY;
      lastPointerMoveAt = typeof performance !== "undefined" ? performance.now() : Date.now();
      scheduleDirector();
    },
    { passive: true },
  );

  const resetCursor = (): void => {
    cursorClientX = null;
    cursorClientY = null;
    scheduleDirector();
  };

  document.addEventListener("mouseleave", resetCursor, { passive: true });
  window.addEventListener("blur", resetCursor, { passive: true });

  const markDirty = (): void => {
    rectsDirty = true;
    if (cursorClientX !== null) scheduleDirector();
  };
  window.addEventListener("scroll", markDirty, { passive: true, capture: true });
  window.addEventListener("resize", markDirty, { passive: true });
}

export function registerParallaxTarget(
  el: HTMLElement,
  inView: boolean,
  onFrame: (px: number, py: number, engage: number) => void,
  initialTension = 0.55,
  initialAutoMotion = true,
): {
  setInView: (visible: boolean) => void;
  setTension: (tension: number) => void;
  setAutoMotion: (enabled: boolean) => void;
  markRectDirty: () => void;
  dispose: () => void;
} {
  ensureDirectorListeners();
  const entry: MountedParallaxTarget = {
    el,
    inView,
    onFrame,
    cx: 0,
    cy: 0,
    cw: 200,
    ch: 300,
    curX: 0,
    curY: 0,
    velX: 0,
    velY: 0,
    tension: initialTension,
    autoMotion: initialAutoMotion,
    phase: ((targetSeed++ * 2.399963) % (Math.PI * 2)),
    curEngage: 0,
    intro: 0,
  };
  mountedTargets.add(entry);
  rectsDirty = true;
  onFrame(0, 0, 0);
  if (inView) scheduleDirector();

  return {
    setInView: (visible: boolean) => {
      if (entry.inView === visible) return;
      entry.inView = visible;
      if (visible) {
        rectsDirty = true;
        scheduleDirector();
      }
    },
    setTension: (nextTension: number) => {
      entry.tension = Math.max(0, Math.min(1, nextTension));
    },
    setAutoMotion: (enabled: boolean) => {
      entry.autoMotion = enabled;
      if (enabled && entry.inView) scheduleDirector();
    },
    markRectDirty: () => {
      rectsDirty = true;
      scheduleDirector();
    },
    dispose: () => {
      mountedTargets.delete(entry);
    },
  };
}

// ───────────────────────────── Shared Crisp Catmull-Rom + CAS GLSL Snippet ─────────────────────────────

const CRISP_SAMPLER_GLSL = `
vec2 mirrorClamp(vec2 uv) {
  vec2 m = abs(uv);
  return 1.0 - abs(1.0 - mod(m, 2.0));
}

vec3 sampleCrisp(sampler2D tex, vec2 uv, vec2 texSize, float sharpAmt) {
  vec2 clamped = mirrorClamp(uv);
  vec2 samplePos = clamped * texSize;
  vec2 texPos1 = floor(samplePos - 0.5) + 0.5;
  vec2 f = samplePos - texPos1;

  vec2 w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
  vec2 w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
  vec2 w2 = f * (0.5 + f * (2.0 - 1.5 * f));
  vec2 w3 = f * f * (-0.5 + 0.5 * f);

  vec2 w12 = w1 + w2;
  vec2 offset12 = w2 / max(w12, vec2(1e-5));

  vec2 invSize = 1.0 / texSize;
  vec2 tc0  = clamp((texPos1 - 1.0) * invSize, 0.001, 0.999);
  vec2 tc3  = clamp((texPos1 + 2.0) * invSize, 0.001, 0.999);
  vec2 tc12 = clamp((texPos1 + offset12) * invSize, 0.001, 0.999);

  float sw0 = w12.x * w0.y;
  float sw1 = w0.x  * w12.y;
  float sw2 = w12.x * w12.y;
  float sw3 = w3.x  * w12.y;
  float sw4 = w12.x * w3.y;
  float wSum = sw0 + sw1 + sw2 + sw3 + sw4;

  vec3 bicubic = (
    texture2D(tex, vec2(tc12.x, tc0.y)).rgb  * sw0 +
    texture2D(tex, vec2(tc0.x,  tc12.y)).rgb * sw1 +
    texture2D(tex, vec2(tc12.x, tc12.y)).rgb * sw2 +
    texture2D(tex, vec2(tc3.x,  tc12.y)).rgb * sw3 +
    texture2D(tex, vec2(tc12.x, tc3.y)).rgb  * sw4
  ) / max(wSum, 1e-5);

  if (sharpAmt > 0.01) {
    vec3 n = texture2D(tex, clamp(clamped + vec2(0.0, -invSize.y), 0.001, 0.999)).rgb;
    vec3 s = texture2D(tex, clamp(clamped + vec2(0.0,  invSize.y), 0.001, 0.999)).rgb;
    vec3 e = texture2D(tex, clamp(clamped + vec2( invSize.x, 0.0), 0.001, 0.999)).rgb;
    vec3 w = texture2D(tex, clamp(clamped + vec2(-invSize.x, 0.0), 0.001, 0.999)).rgb;
    vec3 minC = min(bicubic, min(min(n, s), min(e, w)));
    vec3 maxC = max(bicubic, max(max(n, s), max(e, w)));
    vec3 amp = clamp(min(minC, 1.0 - maxC) / max(maxC, vec3(1e-4)), 0.0, 1.0);
    vec3 casW = -sqrt(amp) * (0.18 * sharpAmt);
    bicubic = clamp((bicubic + (n + s + e + w) * casW) / (1.0 + 4.0 * casW), 0.0, 1.0);
  }
  return clamp(bicubic, 0.0, 1.0);
}
`;

// ───────────────────────────── Modes 1, 3 & 4: MoGe-2 Metric Mesh / TripoSR Figurine / Combo Rim-Light ─────────────────────────────

const MESH_COLS = 136;
const MESH_ROWS = 136;

/**
 * Unified 3D Scene Vertex Shader supporting:
 * - `uStyle == 0` (Mode 1 `moge3d`): Metric FOV-calibrated 3D point-cloud surface + MoGe normal shading.
 * - `uStyle == 1` (Mode 3 `figure3d`): Detached 3D anime character figurine (`matte` sculpted volume +
 *    recessed diorama stage with dynamic 3D drop-shadow!).
 * - `uStyle == 2` (Mode 4 `combo3d`): MoGe-2 metric 3D surface rendered over Flash3D Gaussian backdrop
 *    with real-time cursor-tracked anime Fresnel rim-light & specular sheen!
 */
const SCENE3D_VS = `
attribute vec2 aGridUv;
varying vec2 vTexUv;
varying vec2 vStageBaseUv;
varying float vCliff;
varying float vMatte;

uniform sampler2D uDepth;
uniform sampler2D uNormal;
uniform vec2 uCoverScale;
uniform vec2 uAngles;
uniform vec2 uDmTexel;
uniform float uRelief;
uniform float uFocus;
uniform float uZoom;
uniform float uTanFov;
uniform float uAspect;
uniform float uPass;
uniform float uStyle;

float readD(vec2 uv) {
  return texture2D(uDepth, clamp(uv, 0.002, 0.998)).r;
}

vec3 readNM(vec2 uv) {
  return texture2D(uNormal, clamp(uv, 0.002, 0.998)).rgb;
}

void main() {
  vec2 baseUv = (aGridUv - 0.5) * uCoverScale + 0.5;
  float d0 = readD(baseUv);
  vec3 nm0 = readNM(baseUv);
  float matte = nm0.b;
  float nzEst = sqrt(max(0.05, 1.0 - dot(nm0.rg * 2.0 - 1.0, nm0.rg * 2.0 - 1.0)));

  float dUse = d0;
  vec2 sampleUv = baseUv;
  float cliff = 0.0;

  if (uPass < 0.5) {
    // Pass 0: Smooth gradient-guided backdrop shift avoids discrete direction snaps across silhouettes!
    vec2 s1 = uDmTexel * 2.5;
    vec2 s2 = uDmTexel * 5.0;
    float dMin = d0;
    dMin = min(dMin, min(readD(baseUv + vec2(s1.x, 0.0)), readD(baseUv - vec2(s1.x, 0.0))));
    dMin = min(dMin, min(readD(baseUv + vec2(0.0, s1.y)), readD(baseUv - vec2(0.0, s1.y))));
    float dR1 = readD(baseUv + vec2(s1.x, 0.0));
    float dL1 = readD(baseUv - vec2(s1.x, 0.0));
    float dB1 = readD(baseUv + vec2(0.0, s1.y));
    float dU1 = readD(baseUv - vec2(0.0, s1.y));
    float dR2 = readD(baseUv + vec2(s2.x, 0.0));
    float dL2 = readD(baseUv - vec2(s2.x, 0.0));
    float dB2 = readD(baseUv + vec2(0.0, s2.y));
    float dU2 = readD(baseUv - vec2(0.0, s2.y));
    dMin = min(dMin, min(min(dR2, dL2), min(dB2, dU2)));

    vec2 grad = vec2((dR1 - dL1) * 0.65 + (dR2 - dL2) * 0.35, (dB1 - dU1) * 0.65 + (dB2 - dU2) * 0.35);
    float gLen = length(grad);
    vec2 shiftDir = gLen > 0.001 ? (-grad / gLen) : vec2(0.0);
    float cliffAmt = smoothstep(0.05, 0.24, gLen);

    if (uStyle > 0.5 && uStyle < 1.5) {
      dUse = min(dMin, 0.18);
      if (matte > 0.42 || gLen > 0.05) {
        sampleUv = clamp(baseUv + shiftDir * uDmTexel * (5.2 * max(cliffAmt, matte > 0.42 ? 0.65 : 0.0)), 0.002, 0.998);
      }
    } else {
      dUse = max(0.0, mix(d0, dMin, smoothstep(0.05, 0.20, d0 - dMin)) - 0.015);
      if (gLen > 0.05) {
        sampleUv = clamp(baseUv + shiftDir * uDmTexel * (3.6 * cliffAmt), 0.002, 0.998);
      }
    }
  } else {
    // Pass 1: Metric 3D Figures & Foreground Planes
    vec2 stepNear = uDmTexel * 1.4;
    float cL = readD(baseUv - vec2(stepNear.x, 0.0));
    float cR = readD(baseUv + vec2(stepNear.x, 0.0));
    float cU = readD(baseUv - vec2(0.0, stepNear.y));
    float cB = readD(baseUv + vec2(0.0, stepNear.y));
    cliff = max(abs(cR - cL), abs(cB - cU));

    if (uStyle > 0.5 && uStyle < 1.5) {
      // Mode 3 (TripoSR Anime Figurine): sculpt rounded 3D figurine volume inside character matte!
      dUse = mix(min(d0, 0.18), d0 + 0.11 + 0.06 * nzEst, smoothstep(0.18, 0.58, matte));
    } else {
      // Modes 1 & 4: Blend continuous depth with 4-cel layers gently so hair & limbs never split open!
      float celCliff = max(
        abs(readNM(baseUv + vec2(stepNear.x, 0.0)).b - readNM(baseUv - vec2(stepNear.x, 0.0)).b),
        abs(readNM(baseUv + vec2(0.0, stepNear.y)).b - readNM(baseUv - vec2(0.0, stepNear.y)).b)
      );
      cliff = max(cliff, celCliff * 0.35);
      dUse = mix(d0, matte, 0.65);
    }
  }

  // FOV-calibrated metric pinhole unprojection (exact 2D identity at yaw == 0, pitch == 0!):
  float fScaleY = max(0.28, uTanFov);
  float fScaleX = fScaleY * uAspect;
  float z = 1.0 - (dUse - uFocus) * uRelief;
  vec3 pos = vec3((aGridUv.x * 2.0 - 1.0) * fScaleX * z, (1.0 - aGridUv.y * 2.0) * fScaleY * z, z);

  // 3D Camera Orbit around focal pivot (0, 0, 1.0):
  vec3 rel = pos - vec3(0.0, 0.0, 1.0);
  float cy = cos(uAngles.x);
  float sy = sin(uAngles.x);
  vec3 r1 = vec3(rel.x * cy + rel.z * sy, rel.y, -rel.x * sy + rel.z * cy);
  float cx = cos(uAngles.y);
  float sx = sin(uAngles.y);
  vec3 r2 = vec3(r1.x, r1.y * cx - r1.z * sx, r1.y * sx + r1.z * cx);
  vec3 cam = r2 + vec3(0.0, 0.0, 1.0);

  float safeZ = max(0.35, cam.z);
  vec2 ndc = vec2(cam.x / (safeZ * fScaleX), cam.y / (safeZ * fScaleY)) * uZoom;
  float ndcZ = clamp((safeZ - 1.0) * 2.2 + (uPass < 0.5 ? 0.015 : 0.0), -0.98, 0.98);

  vTexUv = sampleUv;
  vStageBaseUv = baseUv;
  vCliff = cliff;
  vMatte = matte;
  gl_Position = vec4(ndc, ndcZ, 1.0);
}
`;

const SCENE3D_FS = `
precision highp float;
varying vec2 vTexUv;
varying vec2 vStageBaseUv;
varying float vCliff;
varying float vMatte;

uniform sampler2D uColor;
uniform sampler2D uNormal;
uniform vec2 uColorSize;
uniform vec2 uAngles;
uniform float uSharp;
uniform float uPass;
uniform float uStyle;
uniform float uEngage;
uniform float uEffect;

${CRISP_SAMPLER_GLSL}

vec3 applyAiEffect(vec3 col, vec3 N, float celLayer, vec2 uv, vec2 tilt, float engage, float effectId) {
  float tiltMag = min(1.0, length(tilt) * 9.5) * engage;
  vec2 tiltDir = normalize(tilt + vec2(1e-5, 1e-5));
  if (effectId > 0.5 && effectId < 1.5) {
    // 1: WarmSakura — golden/sakura rim glow + warm highlight sheen
    float rim = pow(1.0 - max(0.0, N.z), 2.0) * max(0.0, dot(N.xy, tiltDir));
    return clamp(col + vec3(1.0, 0.84, 0.78) * rim * (0.25 + 0.75 * celLayer) * 0.34 * tiltMag, 0.0, 1.0);
  }
  if (effectId > 1.5 && effectId < 2.5) {
    // 2: CyberNeon — crisp cyan/violet anime contour rim-light + hair specular
    float rim = pow(1.0 - max(0.0, N.z), 2.2) * max(0.0, dot(N.xy, tiltDir));
    vec3 neon = mix(vec3(0.38, 0.86, 1.0), vec3(0.88, 0.45, 1.0), clamp(uv.y, 0.0, 1.0));
    return clamp(col + neon * rim * (0.30 + 0.70 * celLayer) * 0.40 * tiltMag, 0.0, 1.0);
  }
  if (effectId > 2.5 && effectId < 3.5) {
    // 3: HoloFoil — collector-card diagonal holographic sheen
    float band = sin((uv.x * 1.15 - uv.y * 0.85 + (tilt.x - tilt.y) * 5.5) * 9.0);
    float sheen = smoothstep(0.55, 0.99, band) * 0.11 * tiltMag;
    vec3 rainbow = 0.5 + 0.5 * cos(vec3(0.0, 2.1, 4.2) + (uv.x + uv.y) * 4.0 + tilt.x * 12.0);
    return clamp(col + rainbow * sheen, 0.0, 1.0);
  }
  if (effectId > 3.5) {
    // 4: CinematicDiorama — crisp subtle aerial micro-contrast without dark edge halos
    return clamp((col - 0.5) * (1.0 + 0.06 * tiltMag) + 0.5, 0.0, 1.0);
  }
  // 0: CleanMultiplane — pure anime artwork without silhouette darkening
  return clamp(col, 0.0, 1.0);
}

void main() {
  vec2 colorUv = clamp(vTexUv, 0.002, 0.998);
  vec3 nm = texture2D(uNormal, colorUv).rgb;
  float matte = nm.b;

  vec2 nxy = nm.rg * 2.0 - 1.0;
  float nz = sqrt(max(0.04, 1.0 - dot(nxy, nxy)));
  vec3 N = normalize(vec3(nxy, nz));

  if (uStyle > 0.5 && uStyle < 1.5) {
    // ── Mode 3: TripoSR / Anime 3D Character Figurine Diorama ──
    if (uPass > 0.5) {
      if (vMatte < 0.20 || vCliff > 0.22) discard;
      vec3 col = sampleCrisp(uColor, colorUv, uColorSize, uSharp);
      float bevel = smoothstep(0.11, 0.20, vCliff);
      vec3 lightDir = normalize(vec3(uAngles.x * 4.5, uAngles.y * 4.5, 0.85));
      float diff = clamp(dot(N, lightDir), -0.15, 0.35);
      col = mix(col + diff * 0.09 * uEngage, col * 0.82 + vec3(0.06), bevel * 0.55);
      col = applyAiEffect(col, N, matte, colorUv, uAngles, uEngage, uEffect);
      gl_FragColor = vec4(clamp(col, 0.0, 1.0), 1.0);
      return;
    } else {
      vec3 stageCol = sampleCrisp(uColor, colorUv, uColorSize, uSharp * 0.45);
      gl_FragColor = vec4(clamp(stageCol * 0.96, 0.0, 1.0), 1.0);
      return;
    }
  }

  // Modes 1 (MoGe-2 Multiplane) & 4 (Combo): anti-aliased edge feathering across steep cliff triangles!
  float edgeAlpha = 1.0;
  if (uPass > 0.5) {
    edgeAlpha = 1.0 - smoothstep(0.15, 0.30, vCliff);
    if (edgeAlpha < 0.02) {
      discard;
    }
  }

  vec3 col = sampleCrisp(uColor, colorUv, uColorSize, uSharp);

  if (uStyle > 1.5) {
    // ── Mode 4: Combo (MoGe-2 Multiplane + 3DGS Backdrop + Anime 3D Normal Rim-Light & Sheen) ──
    float tiltMag = min(1.0, length(uAngles) * 9.5) * uEngage;
    vec2 tiltDir = normalize(uAngles + vec2(1e-5, 1e-5));
    vec3 L = normalize(vec3(uAngles.x * 5.2, uAngles.y * 5.2, 0.70));
    vec3 H = normalize(L + vec3(0.0, 0.0, 1.0));

    float fresnel = pow(1.0 - max(0.0, N.z), 2.1) * max(0.0, dot(N.xy, tiltDir));
    vec3 rimTint = mix(vec3(1.0, 0.95, 0.88), clamp(col * 1.45 + 0.20, 0.0, 1.0), 0.55);
    vec3 rimLight = rimTint * fresnel * (0.30 + 0.70 * matte) * 0.42 * tiltMag;
    float spec = smoothstep(0.84, 0.97, max(0.0, dot(N, H))) * matte * 0.10 * tiltMag;
    float keyShade = clamp(dot(N.xy, tiltDir), -0.25, 0.35) * 0.06 * tiltMag;

    col = applyAiEffect(col + rimLight + spec + keyShade, N, matte, colorUv, uAngles, uEngage, uEffect);
    gl_FragColor = vec4(clamp(col, 0.0, 1.0), edgeAlpha);
  } else {
    // ── Mode 1: MoGe-2 Multiplane 4-Cel 3D Point-Cloud + AI Adaptive Effect ──
    float subtleShade = clamp(dot(N.xy, uAngles) * 1.8, -0.03, 0.055) * uEngage;
    col = applyAiEffect(col + subtleShade, N, matte, colorUv, uAngles, uEngage, uEffect);
    gl_FragColor = vec4(clamp(col, 0.0, 1.0), edgeAlpha);
  }
}
`;

// ───────────────────────────── Mode 2: Multi-Layer 3D Gaussian Splatting (Flash3D Style) ─────────────────────────────

const SPLAT_COLS = 76;
const SPLAT_ROWS = 114;

/**
 * Multi-Layer 3D Gaussian Splatting Vertex Shader (`GSPLAT_VS`):
 * Predicts & renders TWO stacked layers of anisotropic 3D Gaussians (`aSplat = vec4(u, v, quadX, quadY)`):
 * - `uLayer == 0`: Spatially offset occluded background Gaussians (Flash3D offset decoder style) with
 *    expanded 3D scale (`2.55×` cell spacing) filling hidden regions behind character silhouettes.
 * - `uLayer == 1`: Surface-oriented foreground & midground 3D Gaussians foreshortened by the 3D surface
 *    normal `(Nx, Ny, Nz)` and shrunk cleanly at depth discontinuities (`cliff`) so zero splats bleed!
 */
const GSPLAT_VS = `
attribute vec4 aSplat;
varying vec2 vTexUv;
varying vec2 vQuad;
varying float vAlpha;
varying float vRim;

uniform sampler2D uDepth;
uniform sampler2D uNormal;
uniform vec2 uCoverScale;
uniform vec2 uAngles;
uniform vec2 uDmTexel;
uniform vec2 uCellClip;
uniform float uRelief;
uniform float uFocus;
uniform float uZoom;
uniform float uTanFov;
uniform float uAspect;
uniform float uLayer;
uniform float uPrepass;

float readD(vec2 uv) {
  return texture2D(uDepth, clamp(uv, 0.002, 0.998)).r;
}

void main() {
  vec2 gridUv = aSplat.xy;
  vec2 corner = aSplat.zw;
  vec2 baseUv = (gridUv - 0.5) * uCoverScale + 0.5;

  float d0 = readD(baseUv);
  vec3 nm = texture2D(uNormal, clamp(baseUv, 0.002, 0.998)).rgb;
  vec2 nxy = nm.rg * 2.0 - 1.0;

  float dUse = d0;
  vec2 sampleUv = baseUv;
  float scaleMul = 2.05;
  float opacity = 1.0;

  if (uLayer < 0.5) {
    // Layer 0 (Flash3D Offset Background Gaussians): smooth gradient-guided shift prevents block smears!
    vec2 s1 = uDmTexel * 2.5;
    vec2 s2 = uDmTexel * 5.0;
    float dMin = d0;
    dMin = min(dMin, min(readD(baseUv + vec2(s1.x, 0.0)), readD(baseUv - vec2(s1.x, 0.0))));
    dMin = min(dMin, min(readD(baseUv + vec2(0.0, s1.y)), readD(baseUv - vec2(0.0, s1.y))));
    float dR1 = readD(baseUv + vec2(s1.x, 0.0));
    float dL1 = readD(baseUv - vec2(s1.x, 0.0));
    float dB1 = readD(baseUv + vec2(0.0, s1.y));
    float dU1 = readD(baseUv - vec2(0.0, s1.y));
    float dR2 = readD(baseUv + vec2(s2.x, 0.0));
    float dL2 = readD(baseUv - vec2(s2.x, 0.0));
    float dB2 = readD(baseUv + vec2(0.0, s2.y));
    float dU2 = readD(baseUv - vec2(0.0, s2.y));
    dMin = min(dMin, min(min(dR2, dL2), min(dB2, dU2)));

    vec2 grad = vec2((dR1 - dL1) * 0.65 + (dR2 - dL2) * 0.35, (dB1 - dU1) * 0.65 + (dB2 - dU2) * 0.35);
    float gLen = length(grad);
    vec2 shiftDir = gLen > 0.001 ? (-grad / gLen) : vec2(0.0);
    dUse = max(0.0, mix(d0, dMin, smoothstep(0.05, 0.20, d0 - dMin)) - 0.02);
    if (gLen > 0.05) {
      sampleUv = clamp(baseUv + shiftDir * uDmTexel * (3.6 * smoothstep(0.05, 0.24, gLen)), 0.002, 0.998);
    }
    scaleMul = 2.65;
  } else {
    // Layer 1 (Surface-Aligned Foreground 3D Gaussians):
    vec2 stepNear = uDmTexel * 1.5;
    float cliff = max(
      abs(readD(baseUv + vec2(stepNear.x, 0.0)) - readD(baseUv - vec2(stepNear.x, 0.0))),
      abs(readD(baseUv + vec2(0.0, stepNear.y)) - readD(baseUv - vec2(0.0, stepNear.y)))
    );
    scaleMul = mix(2.15, 0.95, smoothstep(0.10, 0.22, cliff));
    opacity = 1.0 - smoothstep(0.14, 0.23, cliff);
  }

  float fScaleY = max(0.28, uTanFov);
  float fScaleX = fScaleY * uAspect;
  float z = 1.0 - (dUse - uFocus) * uRelief;
  vec3 pos = vec3((gridUv.x * 2.0 - 1.0) * fScaleX * z, (1.0 - gridUv.y * 2.0) * fScaleY * z, z);

  vec3 rel = pos - vec3(0.0, 0.0, 1.0);
  float cy = cos(uAngles.x);
  float sy = sin(uAngles.x);
  vec3 r1 = vec3(rel.x * cy + rel.z * sy, rel.y, -rel.x * sy + rel.z * cy);
  float cx = cos(uAngles.y);
  float sx = sin(uAngles.y);
  vec3 r2 = vec3(r1.x, r1.y * cx - r1.z * sx, r1.y * sx + r1.z * cx);
  vec3 cam = r2 + vec3(0.0, 0.0, 1.0);

  float safeZ = max(0.35, cam.z);
  vec2 centerNdc = vec2(cam.x / (safeZ * fScaleX), cam.y / (safeZ * fScaleY)) * uZoom;

  // Anisotropic 2D EWA splat covariance foreshortened by 3D surface normal tilt:
  vec2 aniso = vec2(1.0 - abs(nxy.x) * 0.22, 1.0 - abs(nxy.y) * 0.22);
  float preShrink = uPrepass > 0.5 ? 0.55 : 1.0;
  vec2 splatOffset = corner * uCellClip * (scaleMul * preShrink / safeZ) * aniso * uZoom;

  // Sub-pixel UV interpolation across the Gaussian footprint keeps high-DPI anime lines razor-sharp!
  vec2 uvDelta = vec2(corner.x, -corner.y) * (uCellClip * 0.5 * scaleMul * preShrink) * uCoverScale;
  vTexUv = sampleUv + uvDelta * (uLayer < 0.5 ? 0.65 : 0.92);
  vQuad = corner;
  vAlpha = opacity;
  vRim = clamp(dot(nxy, uAngles) * 1.6, -0.025, 0.055);

  float zBias = uLayer < 0.5 ? 0.028 : (uPrepass > 0.5 ? 0.011 : 0.0);
  float ndcZ = clamp((safeZ - 1.0) * 2.2 + zBias, -0.98, 0.98);
  if (opacity < 0.03) {
    gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
  } else {
    gl_Position = vec4(centerNdc + splatOffset, ndcZ, 1.0);
  }
}
`;

const GSPLAT_FS = `
precision highp float;
varying vec2 vTexUv;
varying vec2 vQuad;
varying float vAlpha;
varying float vRim;

uniform sampler2D uColor;
uniform vec2 uColorSize;
uniform float uSharp;
uniform float uPrepass;

${CRISP_SAMPLER_GLSL}

void main() {
  float r2 = dot(vQuad, vQuad);
  if (r2 > 1.0) discard;
  if (uPrepass > 0.5) {
    if (vAlpha < 0.55) discard;
    gl_FragColor = vec4(0.0, 0.0, 0.0, 1.0);
    return;
  }
  // Smooth elliptical 3D Gaussian kernel G(x) = exp(-0.5 * r^2 * sigma^-2):
  float gauss = exp(-2.35 * r2) * smoothstep(1.0, 0.72, r2);
  float a = clamp(gauss * vAlpha * 1.35, 0.0, 1.0);
  if (a < 0.02) discard;
  vec3 col = clamp(sampleCrisp(uColor, vTexUv, uColorSize, uSharp) + vRim, 0.0, 1.0);
  gl_FragColor = vec4(col, a);
}
`;

// ───────────────────────────── Classic 2.5D Ray-March Fallback Shader ─────────────────────────────

const VERTEX_SHADER = `
attribute vec2 aPos;
varying vec2 vUv;
void main() {
  vUv = vec2(aPos.x * 0.5 + 0.5, 0.5 - aPos.y * 0.5);
  gl_Position = vec4(aPos, 0.0, 1.0);
}
`;

const FRAGMENT_SHADER = `
precision highp float;
varying vec2 vUv;

uniform sampler2D uColor;
uniform sampler2D uDepth;
uniform sampler2D uNormal;
uniform vec2 uCoverScale;
uniform vec2 uOffset;
uniform vec2 uColorSize;
uniform vec2 uDmTexel;
uniform float uZoom;
uniform float uFocus;
uniform float uEngage;
uniform float uSharp;
uniform float uFlatMode;
uniform float uEffect;

${CRISP_SAMPLER_GLSL}

float sampleLayeredD(vec2 uv) {
  vec2 c = clamp(uv, 0.002, 0.998);
  float d = texture2D(uDepth, c).r;
  float cel = texture2D(uNormal, c).b;
  return mix(d, cel, 0.65);
}

void main() {
  vec2 p = vUv - 0.5;
  float persp = 1.0 / (1.0 + dot(p, uOffset * 0.65));
  vec2 centered = p * persp * uCoverScale * uZoom + 0.5;

  if (uFlatMode > 0.5) {
    vec3 col = sampleCrisp(uColor, centered - uOffset * 0.18, uColorSize, uSharp);
    if (uEffect > 2.5 && uEffect < 3.5) {
      // HoloFoil collector-card sweep on typography posters like "AKIRA"!
      float tiltMag = min(1.0, length(uOffset) * 32.0) * uEngage;
      float band = sin((vUv.x * 1.15 - vUv.y * 0.85 + (uOffset.x - uOffset.y) * 18.0) * 9.0);
      vec3 rainbow = 0.5 + 0.5 * cos(vec3(0.0, 2.1, 4.2) + (vUv.x + vUv.y) * 4.0);
      col = clamp(col + rainbow * smoothstep(0.55, 0.99, band) * 0.12 * tiltMag, 0.0, 1.0);
    }
    gl_FragColor = vec4(col, 1.0);
    return;
  }

  // Multiplane 4-Cel Layer Ray Compositor:
  vec2 nearUv = centered - uOffset * (1.0 - uFocus);
  vec2 farUv  = centered + uOffset * uFocus;

  const int STEPS = 16;
  float prevRay = 1.0;
  float prevMap = sampleLayeredD(nearUv);
  float hitT = 1.0;
  bool hit = false;

  for (int i = 1; i <= STEPS; i++) {
    float t = float(i) / float(STEPS);
    float rayD = 1.0 - t;
    vec2 uv = mix(nearUv, farUv, t);
    float mapD = sampleLayeredD(uv);
    if (mapD >= rayD && !hit) {
      float denom = (mapD - rayD) - (prevMap - prevRay);
      float frac = abs(denom) > 1e-4 ? clamp((prevRay - prevMap) / denom, 0.0, 1.0) : 0.5;
      hitT = (float(i - 1) + frac) / float(STEPS);
      hit = true;
    }
    prevRay = rayD;
    prevMap = mapD;
  }

  vec2 finalUv = hit ? mix(nearUv, farUv, hitT) : farUv;

  vec2 gStep = uDmTexel * 2.0;
  float dL = sampleLayeredD(finalUv - vec2(gStep.x, 0.0));
  float dR = sampleLayeredD(finalUv + vec2(gStep.x, 0.0));
  float dU = sampleLayeredD(finalUv - vec2(0.0, gStep.y));
  float dB = sampleLayeredD(finalUv + vec2(0.0, gStep.y));
  vec2 grad = vec2(dR - dL, dB - dU);
  float gradMag = length(grad);

  if (gradMag > 0.14 && hit) {
    vec2 toLowDepth = -grad / gradMag;
    float disocc = max(0.0, dot(toLowDepth, normalize(farUv - nearUv + vec2(1e-6))));
    finalUv += toLowDepth * uDmTexel * 3.4 * disocc * smoothstep(0.14, 0.34, gradMag);
  }

  vec3 color = sampleCrisp(uColor, finalUv, uColorSize, uSharp);
  vec3 nm = texture2D(uNormal, clamp(finalUv, 0.002, 0.998)).rgb;

  vec2 lightDir = normalize(uOffset + vec2(1e-5, 1e-5));
  float rim = clamp(dot((nm.rg * 2.0 - 1.0) * 1.2, lightDir), -0.03, 0.07) * uEngage * min(1.0, length(uOffset) * 22.0);
  vec3 rimTint = uEffect > 1.5 && uEffect < 2.5 ? vec3(0.45, 0.88, 1.0) : vec3(1.0, 0.94, 0.88);

  gl_FragColor = vec4(clamp(color + rimTint * max(0.0, rim), 0.0, 1.0), 1.0);
}
`;

// ───────────────────────────── WebGL Pipeline & GPU Resource Pool ─────────────────────────────

interface GpuEntry {
  colorTex: WebGLTexture;
  dmTex: WebGLTexture;
  nmTex: WebGLTexture;
  ownsNmTex: boolean;
  usedUpscaledFg: boolean;
  depthVersion: number;
  srcW: number;
  srcH: number;
}

interface Mesh3DResources {
  program: WebGLProgram;
  vbo: WebGLBuffer;
  ibo: WebGLBuffer;
  indexCount: number;
  indexType: number;
  aGridUv: number;
  uCoverScale: WebGLUniformLocation | null;
  uAngles: WebGLUniformLocation | null;
  uDmTexel: WebGLUniformLocation | null;
  uColorSize: WebGLUniformLocation | null;
  uRelief: WebGLUniformLocation | null;
  uFocus: WebGLUniformLocation | null;
  uZoom: WebGLUniformLocation | null;
  uTanFov: WebGLUniformLocation | null;
  uAspect: WebGLUniformLocation | null;
  uSharp: WebGLUniformLocation | null;
  uPass: WebGLUniformLocation | null;
  uStyle: WebGLUniformLocation | null;
  uEngage: WebGLUniformLocation | null;
  uEffect: WebGLUniformLocation | null;
}

interface GSplatResources {
  program: WebGLProgram;
  vbo: WebGLBuffer;
  vertexCount: number;
  aSplat: number;
  uCoverScale: WebGLUniformLocation | null;
  uAngles: WebGLUniformLocation | null;
  uDmTexel: WebGLUniformLocation | null;
  uCellClip: WebGLUniformLocation | null;
  uColorSize: WebGLUniformLocation | null;
  uRelief: WebGLUniformLocation | null;
  uFocus: WebGLUniformLocation | null;
  uZoom: WebGLUniformLocation | null;
  uTanFov: WebGLUniformLocation | null;
  uAspect: WebGLUniformLocation | null;
  uSharp: WebGLUniformLocation | null;
  uLayer: WebGLUniformLocation | null;
  uPrepass: WebGLUniformLocation | null;
}

interface GlPipeline {
  canvas: HTMLCanvasElement;
  gl: WebGLRenderingContext;
  program: WebGLProgram;
  quadVbo: WebGLBuffer;
  neutralNmTex: WebGLTexture;
  aPos: number;
  mesh3d: Mesh3DResources | null;
  gsplat: GSplatResources | null;
  anisoExt: EXT_texture_filter_anisotropic | null;
  maxAniso: number;
  uCoverScale: WebGLUniformLocation | null;
  uOffset: WebGLUniformLocation | null;
  uColorSize: WebGLUniformLocation | null;
  uDmTexel: WebGLUniformLocation | null;
  uZoom: WebGLUniformLocation | null;
  uFocus: WebGLUniformLocation | null;
  uEngage: WebGLUniformLocation | null;
  uSharp: WebGLUniformLocation | null;
  uFlatMode: WebGLUniformLocation | null;
  uEffect: WebGLUniformLocation | null;
  textures: Map<string, GpuEntry>;
}

let pipeline: GlPipeline | null | false = null;

function compileShader(gl: WebGLRenderingContext, type: number, src: string): WebGLShader | null {
  const sh = gl.createShader(type);
  if (!sh) return null;
  gl.shaderSource(sh, src);
  gl.compileShader(sh);
  if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) {
    gl.deleteShader(sh);
    return null;
  }
  return sh;
}

function buildMesh3D(gl: WebGLRenderingContext): Mesh3DResources | null {
  const maxVt = gl.getParameter(gl.MAX_VERTEX_TEXTURE_IMAGE_UNITS) || 0;
  if (maxVt < 2) return null;

  const vs = compileShader(gl, gl.VERTEX_SHADER, SCENE3D_VS);
  const fs = compileShader(gl, gl.FRAGMENT_SHADER, SCENE3D_FS);
  const program = gl.createProgram();
  const vbo = gl.createBuffer();
  const ibo = gl.createBuffer();
  if (!vs || !fs || !program || !vbo || !ibo) return null;

  gl.attachShader(program, vs);
  gl.attachShader(program, fs);
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return null;

  const vw = MESH_COLS + 1;
  const vh = MESH_ROWS + 1;
  const verts = new Float32Array(vw * vh * 2);
  let vp = 0;
  for (let y = 0; y < vh; y++) {
    const v = y / MESH_ROWS;
    for (let x = 0; x < vw; x++) {
      verts[vp++] = x / MESH_COLS;
      verts[vp++] = v;
    }
  }
  const indices = new Uint16Array(MESH_COLS * MESH_ROWS * 6);
  let ip = 0;
  for (let y = 0; y < MESH_ROWS; y++) {
    for (let x = 0; x < MESH_COLS; x++) {
      const i0 = y * vw + x;
      const i1 = i0 + 1;
      const i2 = i0 + vw;
      const i3 = i2 + 1;
      indices[ip++] = i0;
      indices[ip++] = i2;
      indices[ip++] = i1;
      indices[ip++] = i1;
      indices[ip++] = i2;
      indices[ip++] = i3;
    }
  }

  gl.bindBuffer(gl.ARRAY_BUFFER, vbo);
  gl.bufferData(gl.ARRAY_BUFFER, verts, gl.STATIC_DRAW);
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, ibo);
  gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, indices, gl.STATIC_DRAW);

  gl.useProgram(program);
  gl.uniform1i(gl.getUniformLocation(program, "uColor"), 0);
  gl.uniform1i(gl.getUniformLocation(program, "uDepth"), 1);
  gl.uniform1i(gl.getUniformLocation(program, "uNormal"), 2);

  return {
    program,
    vbo,
    ibo,
    indexCount: indices.length,
    indexType: gl.UNSIGNED_SHORT,
    aGridUv: gl.getAttribLocation(program, "aGridUv"),
    uCoverScale: gl.getUniformLocation(program, "uCoverScale"),
    uAngles: gl.getUniformLocation(program, "uAngles"),
    uDmTexel: gl.getUniformLocation(program, "uDmTexel"),
    uColorSize: gl.getUniformLocation(program, "uColorSize"),
    uRelief: gl.getUniformLocation(program, "uRelief"),
    uFocus: gl.getUniformLocation(program, "uFocus"),
    uZoom: gl.getUniformLocation(program, "uZoom"),
    uTanFov: gl.getUniformLocation(program, "uTanFov"),
    uAspect: gl.getUniformLocation(program, "uAspect"),
    uSharp: gl.getUniformLocation(program, "uSharp"),
    uPass: gl.getUniformLocation(program, "uPass"),
    uStyle: gl.getUniformLocation(program, "uStyle"),
    uEngage: gl.getUniformLocation(program, "uEngage"),
    uEffect: gl.getUniformLocation(program, "uEffect"),
  };
}

function buildGSplat3D(gl: WebGLRenderingContext): GSplatResources | null {
  const maxVt = gl.getParameter(gl.MAX_VERTEX_TEXTURE_IMAGE_UNITS) || 0;
  if (maxVt < 2) return null;

  const vs = compileShader(gl, gl.VERTEX_SHADER, GSPLAT_VS);
  const fs = compileShader(gl, gl.FRAGMENT_SHADER, GSPLAT_FS);
  const program = gl.createProgram();
  const vbo = gl.createBuffer();
  if (!vs || !fs || !program || !vbo) return null;

  gl.attachShader(program, vs);
  gl.attachShader(program, fs);
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return null;

  // Build non-indexed billboard quads (`SPLAT_COLS * SPLAT_ROWS * 6` vertices) so zero Uint32 extension is required!
  const splatCount = SPLAT_COLS * SPLAT_ROWS;
  const data = new Float32Array(splatCount * 6 * 4);
  const corners: ReadonlyArray<[number, number]> = [
    [-1, -1],
    [1, -1],
    [-1, 1],
    [-1, 1],
    [1, -1],
    [1, 1],
  ];
  let ptr = 0;
  for (let y = 0; y < SPLAT_ROWS; y++) {
    const v = (y + 0.5) / SPLAT_ROWS;
    for (let x = 0; x < SPLAT_COLS; x++) {
      const u = (x + 0.5) / SPLAT_COLS;
      for (const [cx, cy] of corners) {
        data[ptr++] = u;
        data[ptr++] = v;
        data[ptr++] = cx;
        data[ptr++] = cy;
      }
    }
  }

  gl.bindBuffer(gl.ARRAY_BUFFER, vbo);
  gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW);

  gl.useProgram(program);
  gl.uniform1i(gl.getUniformLocation(program, "uColor"), 0);
  gl.uniform1i(gl.getUniformLocation(program, "uDepth"), 1);
  gl.uniform1i(gl.getUniformLocation(program, "uNormal"), 2);

  return {
    program,
    vbo,
    vertexCount: splatCount * 6,
    aSplat: gl.getAttribLocation(program, "aSplat"),
    uCoverScale: gl.getUniformLocation(program, "uCoverScale"),
    uAngles: gl.getUniformLocation(program, "uAngles"),
    uDmTexel: gl.getUniformLocation(program, "uDmTexel"),
    uCellClip: gl.getUniformLocation(program, "uCellClip"),
    uColorSize: gl.getUniformLocation(program, "uColorSize"),
    uRelief: gl.getUniformLocation(program, "uRelief"),
    uFocus: gl.getUniformLocation(program, "uFocus"),
    uZoom: gl.getUniformLocation(program, "uZoom"),
    uTanFov: gl.getUniformLocation(program, "uTanFov"),
    uAspect: gl.getUniformLocation(program, "uAspect"),
    uSharp: gl.getUniformLocation(program, "uSharp"),
    uLayer: gl.getUniformLocation(program, "uLayer"),
    uPrepass: gl.getUniformLocation(program, "uPrepass"),
  };
}

function getGlPipeline(): GlPipeline | null {
  if (pipeline === false) return null;
  if (pipeline) return pipeline;
  if (typeof document === "undefined" || isJsdom()) {
    pipeline = false;
    return null;
  }

  try {
    const canvas = document.createElement("canvas");
    canvas.width = 640;
    canvas.height = 960;
    const opts: WebGLContextAttributes = { alpha: false, antialias: true, depth: true, stencil: false, premultipliedAlpha: false };
    const gl = (canvas.getContext("webgl2", opts) || canvas.getContext("webgl", opts)) as WebGLRenderingContext | null;
    if (!gl) {
      pipeline = false;
      return null;
    }

    const vs = compileShader(gl, gl.VERTEX_SHADER, VERTEX_SHADER);
    const fs = compileShader(gl, gl.FRAGMENT_SHADER, FRAGMENT_SHADER);
    const program = gl.createProgram();
    const quadVbo = gl.createBuffer();
    const neutralNmTex = gl.createTexture();
    if (!vs || !fs || !program || !quadVbo || !neutralNmTex) {
      pipeline = false;
      return null;
    }

    gl.attachShader(program, vs);
    gl.attachShader(program, fs);
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
      pipeline = false;
      return null;
    }

    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, 0);
    gl.bindBuffer(gl.ARRAY_BUFFER, quadVbo);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, -1, 1, 1, -1, 1, 1]), gl.STATIC_DRAW);

    // 1x1 neutral normal+matte texture `(Nx=0, Ny=0, Matte=0.65)` when an older pack has no `nm` chunk:
    gl.bindTexture(gl.TEXTURE_2D, neutralNmTex);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array([128, 128, 166, 255]));

    const aPos = gl.getAttribLocation(program, "aPos");
    gl.useProgram(program);
    gl.uniform1i(gl.getUniformLocation(program, "uColor"), 0);
    gl.uniform1i(gl.getUniformLocation(program, "uDepth"), 1);
    gl.uniform1i(gl.getUniformLocation(program, "uNormal"), 2);

    const mesh3d = buildMesh3D(gl);
    const gsplat = buildGSplat3D(gl);

    const anisoExt =
      gl.getExtension("EXT_texture_filter_anisotropic") ||
      gl.getExtension("WEBKIT_EXT_texture_filter_anisotropic") ||
      gl.getExtension("MOZ_EXT_texture_filter_anisotropic");
    const maxAniso = anisoExt ? Math.min(8, gl.getParameter(anisoExt.MAX_TEXTURE_MAX_ANISOTROPY_EXT) || 1) : 1;

    const textures = new Map<string, GpuEntry>();
    canvas.addEventListener("webglcontextlost", (e) => {
      e.preventDefault();
      textures.clear();
      pipeline = null;
    });

    pipeline = {
      canvas,
      gl,
      program,
      quadVbo,
      neutralNmTex,
      aPos,
      mesh3d,
      gsplat,
      anisoExt,
      maxAniso,
      uCoverScale: gl.getUniformLocation(program, "uCoverScale"),
      uOffset: gl.getUniformLocation(program, "uOffset"),
      uColorSize: gl.getUniformLocation(program, "uColorSize"),
      uDmTexel: gl.getUniformLocation(program, "uDmTexel"),
      uZoom: gl.getUniformLocation(program, "uZoom"),
      uFocus: gl.getUniformLocation(program, "uFocus"),
      uEngage: gl.getUniformLocation(program, "uEngage"),
      uSharp: gl.getUniformLocation(program, "uSharp"),
      uFlatMode: gl.getUniformLocation(program, "uFlatMode"),
      uEffect: gl.getUniformLocation(program, "uEffect"),
      textures,
    };
    return pipeline;
  } catch {
    pipeline = false;
    return null;
  }
}

function sourceDimensions(src: CanvasImageSource, fallbackW: number, fallbackH: number): [number, number] {
  if (typeof HTMLImageElement !== "undefined" && src instanceof HTMLImageElement) {
    return [src.naturalWidth || fallbackW, src.naturalHeight || fallbackH];
  }
  if (typeof HTMLVideoElement !== "undefined" && src instanceof HTMLVideoElement) {
    return [src.videoWidth || fallbackW, src.videoHeight || fallbackH];
  }
  const anySrc = src as { width?: number; height?: number };
  return [anySrc.width || fallbackW, anySrc.height || fallbackH];
}

function uploadTexture(p: GlPipeline, tex: WebGLTexture | null, source: TexImageSource, aniso = false): WebGLTexture | null {
  const { gl } = p;
  const t = tex ?? gl.createTexture();
  if (!t) return null;
  gl.bindTexture(gl.TEXTURE_2D, t);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
  if (aniso && p.anisoExt && p.maxAniso > 1) {
    gl.texParameterf(gl.TEXTURE_2D, p.anisoExt.TEXTURE_MAX_ANISOTROPY_EXT, p.maxAniso);
  }
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, source);
  return t;
}

function deleteGpuEntry(p: GlPipeline, entry: GpuEntry): void {
  p.gl.deleteTexture(entry.colorTex);
  p.gl.deleteTexture(entry.dmTex);
  if (entry.ownsNmTex) p.gl.deleteTexture(entry.nmTex);
}

function ensureGpuTextures(
  p: GlPipeline,
  key: string,
  colorImg: CanvasImageSource,
  fallbackW: number,
  fallbackH: number,
  depth: DepthRecord,
  allowUpscaledFg: boolean,
): GpuEntry | null {
  const { gl, textures } = p;
  const useFg = allowUpscaledFg && depth.fgSource !== null;
  const chosenSource = (useFg ? depth.fgSource! : colorImg) as CanvasImageSource;
  const effectiveColor = chosenSource as TexImageSource;
  const [srcW, srcH] = useFg
    ? [depth.fgWidth || fallbackW, depth.fgHeight || fallbackH]
    : sourceDimensions(colorImg, fallbackW, fallbackH);

  const hit = textures.get(key);
  if (hit) {
    textures.delete(key);
    if (hit.depthVersion !== depth.version || hit.usedUpscaledFg !== useFg) {
      gl.activeTexture(gl.TEXTURE0);
      if (!uploadTexture(p, hit.colorTex, effectiveColor, true)) return null;
      gl.activeTexture(gl.TEXTURE1);
      if (!uploadTexture(p, hit.dmTex, depth.depthMap as TexImageSource, false)) return null;
      if (depth.normalMap) {
        gl.activeTexture(gl.TEXTURE2);
        const targetNm = hit.ownsNmTex ? hit.nmTex : null;
        const uploadedNm = uploadTexture(p, targetNm, depth.normalMap as TexImageSource, false);
        if (uploadedNm) {
          hit.nmTex = uploadedNm;
          hit.ownsNmTex = true;
        }
      } else {
        if (hit.ownsNmTex) gl.deleteTexture(hit.nmTex);
        hit.nmTex = p.neutralNmTex;
        hit.ownsNmTex = false;
      }
      hit.usedUpscaledFg = useFg;
      hit.depthVersion = depth.version;
      hit.srcW = srcW;
      hit.srcH = srcH;
    }
    textures.set(key, hit);
    return hit;
  }

  gl.activeTexture(gl.TEXTURE0);
  const colorTex = uploadTexture(p, null, effectiveColor, true);
  gl.activeTexture(gl.TEXTURE1);
  const dmTex = uploadTexture(p, null, depth.depthMap as TexImageSource, false);
  let nmTex: WebGLTexture = p.neutralNmTex;
  let ownsNmTex = false;
  if (depth.normalMap) {
    gl.activeTexture(gl.TEXTURE2);
    const up = uploadTexture(p, null, depth.normalMap as TexImageSource, false);
    if (up) {
      nmTex = up;
      ownsNmTex = true;
    }
  }

  if (!colorTex || !dmTex) {
    if (colorTex) gl.deleteTexture(colorTex);
    if (dmTex) gl.deleteTexture(dmTex);
    if (ownsNmTex) gl.deleteTexture(nmTex);
    return null;
  }

  const entry: GpuEntry = {
    colorTex,
    dmTex,
    nmTex,
    ownsNmTex,
    usedUpscaledFg: useFg,
    depthVersion: depth.version,
    srcW,
    srcH,
  };
  textures.set(key, entry);

  while (textures.size > MAX_GPU_TEXTURES) {
    const oldestKey = textures.keys().next().value;
    if (oldestKey === undefined) break;
    const old = textures.get(oldestKey);
    if (old) deleteGpuEntry(p, old);
    textures.delete(oldestKey);
  }
  return entry;
}

export function releaseParallaxGpuKey(key: string): void {
  if (!pipeline) return;
  const old = pipeline.textures.get(key);
  if (old) {
    deleteGpuEntry(pipeline, old);
    pipeline.textures.delete(key);
  }
}

export function coverUvScale(srcW: number, srcH: number, dstW: number, dstH: number): [number, number] {
  const srcAspect = srcW / Math.max(1, srcH);
  const dstAspect = dstW / Math.max(1, dstH);
  if (srcAspect > dstAspect) {
    return [dstAspect / srcAspect, 1];
  }
  return [1, srcAspect / dstAspect];
}

function drawGSplatLayer(
  gl: WebGLRenderingContext,
  gs: GSplatResources,
  scaleX: number,
  scaleY: number,
  yaw: number,
  pitch: number,
  dmW: number,
  dmH: number,
  srcW: number,
  srcH: number,
  relief: number,
  focus: number,
  zoom: number,
  tanFov: number,
  aspect: number,
  sharp: number,
  layer: 0 | 1,
  prepass: boolean,
): void {
  gl.useProgram(gs.program);
  gl.bindBuffer(gl.ARRAY_BUFFER, gs.vbo);
  gl.enableVertexAttribArray(gs.aSplat);
  gl.vertexAttribPointer(gs.aSplat, 4, gl.FLOAT, false, 0, 0);

  gl.uniform2f(gs.uCoverScale, scaleX, scaleY);
  gl.uniform2f(gs.uAngles, yaw, pitch);
  gl.uniform2f(gs.uDmTexel, 1 / Math.max(1, dmW), 1 / Math.max(1, dmH));
  gl.uniform2f(gs.uCellClip, (2 / SPLAT_COLS) * fScaleClip(tanFov, aspect), (2 / SPLAT_ROWS) * Math.max(0.28, tanFov));
  gl.uniform2f(gs.uColorSize, Math.max(2, srcW), Math.max(2, srcH));
  gl.uniform1f(gs.uRelief, relief);
  gl.uniform1f(gs.uFocus, focus);
  gl.uniform1f(gs.uZoom, zoom);
  gl.uniform1f(gs.uTanFov, tanFov);
  gl.uniform1f(gs.uAspect, aspect);
  gl.uniform1f(gs.uSharp, sharp);
  gl.uniform1f(gs.uLayer, layer);
  gl.uniform1f(gs.uPrepass, prepass ? 1 : 0);

  gl.drawArrays(gl.TRIANGLES, 0, gs.vertexCount);
}

function fScaleClip(tanFov: number, aspect: number): number {
  return Math.max(0.28, tanFov) * aspect;
}

export function renderParallaxFrame(params: ParallaxRenderParams): boolean {
  const p = getGlPipeline();
  if (!p) return false;

  const {
    target,
    colorImg,
    colorWidth,
    colorHeight,
    depth,
    pointerX,
    pointerY,
    engage,
    shiftPx,
    intensity,
    key,
    sharpen = true,
    fit = "cover",
    mode = "moge3d",
    tension = 0.55,
    autoEffects = true,
  } = params;
  const w = target.width;
  const h = target.height;
  if (w < 2 || h < 2) return false;

  if (w > p.canvas.width || h > p.canvas.height) {
    p.canvas.width = Math.min(2560, Math.max(p.canvas.width, w));
    p.canvas.height = Math.min(1600, Math.max(p.canvas.height, h));
  }
  const drawW = Math.min(w, p.canvas.width);
  const drawH = Math.min(h, p.canvas.height);

  let gpu: GpuEntry | null;
  try {
    gpu = ensureGpuTextures(p, key, colorImg, colorWidth, colorHeight, depth, sharpen);
  } catch {
    return false;
  }
  if (!gpu) return false;

  const { gl } = p;
  gl.viewport(0, 0, drawW, drawH);

  gl.activeTexture(gl.TEXTURE0);
  gl.bindTexture(gl.TEXTURE_2D, gpu.colorTex);
  gl.activeTexture(gl.TEXTURE1);
  gl.bindTexture(gl.TEXTURE_2D, gpu.dmTex);
  gl.activeTexture(gl.TEXTURE2);
  gl.bindTexture(gl.TEXTURE_2D, gpu.nmTex);

  const [scaleX, scaleY] = fit === "contain" ? [1, 1] : coverUvScale(gpu.srcW, gpu.srcH, drawW, drawH);
  const aspect = drawW / Math.max(1, drawH);
  const tanFov = Math.tan(((depth.fovDeg || 42) * Math.PI) / 360);
  const sharpVal = sharpen ? 1 : 0.35;
  const effectId = autoEffects ? depth.effectPreset : 0;
  // Subtle surface stretch / tautness modulation from `tension` (higher tension -> crisper relief & tauter zoom):
  const tensionBoost = 0.88 + Math.max(0, Math.min(1, tension)) * 0.24;

  // Normalize legacy `"scene3d"` alias to `"moge3d"`:
  const activeMode: ParallaxRenderMode = mode === "scene3d" ? "moge3d" : mode;

  if (activeMode === "gsplat3d" && p.gsplat && depth.sceneMode !== 0) {
    // ── Mode 2: Flash3D-Style Multi-Layer 3D Gaussian Splatting ──
    const gs = p.gsplat;
    const strength = Math.min(1.25, (shiftPx / 18) * intensity * tensionBoost) * depth.shiftScale;
    const maxYaw = fit === "contain" ? 0.080 : 0.120;
    const maxPitch = fit === "contain" ? 0.065 : 0.098;
    const yaw = pointerX * 2 * maxYaw * strength * engage;
    const pitch = -pointerY * 2 * maxPitch * strength * engage;
    const relief = 0.24 * strength * engage;
    const zoom = 1 + Math.min(0.058, (Math.abs(yaw) + Math.abs(pitch)) * 0.44);

    gl.clearColor(0.05, 0.05, 0.07, 1);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);

    // Layer 0: Offset Background 3D Gaussians (blended smoothly across occluded regions)
    gl.disable(gl.DEPTH_TEST);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
    drawGSplatLayer(gl, gs, scaleX, scaleY, yaw, pitch, depth.width, depth.height, gpu.srcW, gpu.srcH, relief, depth.focusDepth, zoom, tanFov, aspect, sharpVal * 0.75, 0, false);

    // Layer 1 Visibility Prepass: populate hardware Z-buffer so front character Gaussians occlude back planes!
    gl.enable(gl.DEPTH_TEST);
    gl.depthFunc(gl.LEQUAL);
    gl.depthMask(true);
    gl.colorMask(false, false, false, false);
    drawGSplatLayer(gl, gs, scaleX, scaleY, yaw, pitch, depth.width, depth.height, gpu.srcW, gpu.srcH, relief, depth.focusDepth, zoom, tanFov, aspect, sharpVal, 1, true);

    // Layer 1 Surface Splatting: smooth EWA Gaussian splats tested against visibility Z-buffer!
    gl.colorMask(true, true, true, true);
    gl.depthMask(false);
    drawGSplatLayer(gl, gs, scaleX, scaleY, yaw, pitch, depth.width, depth.height, gpu.srcW, gpu.srcH, relief, depth.focusDepth, zoom, tanFov, aspect, sharpVal, 1, false);

    gl.depthMask(true);
    gl.disable(gl.BLEND);
    gl.disable(gl.DEPTH_TEST);
  } else if ((activeMode === "moge3d" || activeMode === "figure3d" || activeMode === "combo3d") && p.mesh3d && depth.sceneMode !== 0) {
    // ── Modes 1 (`moge3d`), 3 (`figure3d`), and 4 (`combo3d`) ──
    const m = p.mesh3d;
    const isFigure = activeMode === "figure3d";
    const isCombo = activeMode === "combo3d";
    const styleCode = isFigure ? 1 : isCombo ? 2 : 0;

    const strength = Math.min(1.30, (shiftPx / 18) * intensity * tensionBoost) * depth.shiftScale;
    const isContain = fit === "contain";
    const maxYaw = isContain ? (isFigure ? 0.082 : 0.056) : isFigure ? 0.165 : 0.118;
    const maxPitch = isContain ? (isFigure ? 0.064 : 0.044) : isFigure ? 0.125 : 0.096;
    const yaw = pointerX * 2 * maxYaw * strength * engage;
    const pitch = -pointerY * 2 * maxPitch * strength * engage;
    const relief = (isContain ? (isFigure ? 0.22 : 0.17) : isFigure ? 0.28 : 0.23) * strength * engage;
    const zoom = 1 + Math.min(isContain ? 0.042 : isFigure ? 0.072 : 0.055, (Math.abs(yaw) + Math.abs(pitch)) * 0.42);

    gl.clearColor(0.05, 0.05, 0.07, 1);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);

    if (isCombo && p.gsplat) {
      // Mode 4 Pass 0: Render Flash3D-style volumetric 3D Gaussian backdrop first!
      gl.disable(gl.DEPTH_TEST);
      gl.enable(gl.BLEND);
      gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
      drawGSplatLayer(gl, p.gsplat, scaleX, scaleY, yaw, pitch, depth.width, depth.height, gpu.srcW, gpu.srcH, relief, depth.focusDepth, zoom, tanFov, aspect, sharpVal * 0.8, 0, false);
      gl.disable(gl.BLEND);
      gl.enable(gl.DEPTH_TEST);
      gl.depthFunc(gl.LEQUAL);
    } else {
      gl.enable(gl.DEPTH_TEST);
      gl.depthFunc(gl.LEQUAL);
    }

    gl.useProgram(m.program);
    gl.bindBuffer(gl.ARRAY_BUFFER, m.vbo);
    gl.enableVertexAttribArray(m.aGridUv);
    gl.vertexAttribPointer(m.aGridUv, 2, gl.FLOAT, false, 0, 0);
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, m.ibo);

    gl.uniform2f(m.uCoverScale, scaleX, scaleY);
    gl.uniform2f(m.uAngles, yaw, pitch);
    gl.uniform2f(m.uDmTexel, 1 / Math.max(1, depth.width), 1 / Math.max(1, depth.height));
    gl.uniform2f(m.uColorSize, Math.max(2, gpu.srcW), Math.max(2, gpu.srcH));
    gl.uniform1f(m.uRelief, relief);
    gl.uniform1f(m.uFocus, depth.focusDepth);
    gl.uniform1f(m.uZoom, zoom);
    gl.uniform1f(m.uTanFov, tanFov);
    gl.uniform1f(m.uAspect, aspect);
    gl.uniform1f(m.uSharp, sharpVal);
    gl.uniform1f(m.uStyle, styleCode);
    gl.uniform1f(m.uEngage, engage);
    gl.uniform1f(m.uEffect, effectId);

    if (!isCombo || !p.gsplat) {
      // Pass 0: Occluded 3D Backdrop Shell / Diorama Stage with 3D Drop-Shadow
      gl.uniform1f(m.uPass, 0);
      gl.drawElements(gl.TRIANGLES, m.indexCount, m.indexType, 0);
    }
    // Pass 1: Crisp Metric 3D Figures / Figurine / Anime Rim-Lit Foreground with anti-aliased cliff alpha blend
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
    gl.uniform1f(m.uPass, 1);
    gl.drawElements(gl.TRIANGLES, m.indexCount, m.indexType, 0);
    gl.disable(gl.BLEND);
    gl.disable(gl.DEPTH_TEST);
  } else {
    // ── Classic 2.5D Ray-March / FlatGraphic Mode ──
    gl.disable(gl.DEPTH_TEST);
    gl.useProgram(p.program);
    gl.bindBuffer(gl.ARRAY_BUFFER, p.quadVbo);
    gl.enableVertexAttribArray(p.aPos);
    gl.vertexAttribPointer(p.aPos, 2, gl.FLOAT, false, 0, 0);

    const cssW = Math.max(1, target.clientWidth || 200);
    const cssH = Math.max(1, target.clientHeight || 300);
    const effShift = shiftPx * intensity * depth.shiftScale * 0.68;
    const normW = fit === "contain" ? Math.max(520, cssW * 0.78) : Math.max(180, Math.min(340, cssW));
    const normH = fit === "contain" ? Math.max(300, cssH * 0.78) : Math.max(220, Math.min(480, cssH));
    const maxUvX = Math.min(0.032, (effShift / normW) * scaleX);
    const maxUvY = Math.min(0.032, (effShift / normH) * scaleY);

    const offX = pointerX * 2 * maxUvX * engage;
    const offY = pointerY * 2 * maxUvY * engage;
    const maxUv = Math.max(maxUvX, maxUvY);
    const zoom = 1 - Math.min(0.08, maxUv * 0.8) * engage;

    gl.uniform2f(p.uCoverScale, scaleX, scaleY);
    gl.uniform2f(p.uOffset, offX, offY);
    gl.uniform2f(p.uColorSize, Math.max(2, gpu.srcW), Math.max(2, gpu.srcH));
    gl.uniform2f(p.uDmTexel, 1 / Math.max(1, depth.width), 1 / Math.max(1, depth.height));
    gl.uniform1f(p.uZoom, zoom);
    gl.uniform1f(p.uFocus, depth.focusDepth);
    gl.uniform1f(p.uEngage, engage);
    gl.uniform1f(p.uSharp, sharpVal);
    gl.uniform1f(p.uFlatMode, depth.sceneMode === 0 ? 1 : 0);
    gl.uniform1f(p.uEffect, effectId);

    gl.drawArrays(gl.TRIANGLES, 0, 6);
  }

  const ctx2d = target.getContext("2d");
  if (!ctx2d) return false;
  ctx2d.imageSmoothingEnabled = false;
  ctx2d.drawImage(p.canvas, 0, p.canvas.height - drawH, drawW, drawH, 0, 0, w, h);
  return true;
}
