/**
 * Image and 3D parallax URL routing through the local Rust media server (persistent disk cache).
 * @module img
 */
import { ipc } from "./ipc";

/** Proxy prefix (`http://127.0.0.1:<port>/<token>/img?u=`) once known. */
let base: string | null = null;
/** Depth-map prefix (`http://127.0.0.1:<port>/<token>/depth?u=`) once known. */
let depthPrefix: string | null = null;
/** Server root (`http://127.0.0.1:<port>/<token>`) for `.anlp` 3D parallax routes. */
let parallaxRoot: string | null = null;
/** Pending initialisation shared by all callers. */
let pending: Promise<void> | null = null;

/**
 * Loads the image and parallax proxy prefixes from the backend (idempotent).
 */
export function initImageProxy(): Promise<void> {
  pending ??= Promise.all([
    ipc
      .imageBase()
      .then((b) => {
        base = b;
        if (!parallaxRoot && b.includes("/img?u=")) {
          parallaxRoot = b.slice(0, b.indexOf("/img?u="));
        }
      })
      .catch(() => {
        base = null;
      }),
    ipc
      .depthBase()
      .then((d) => {
        depthPrefix = d;
      })
      .catch(() => {
        depthPrefix = null;
      }),
    ipc
      .parallaxBase()
      .then((p) => {
        parallaxRoot = p;
      })
      .catch(() => undefined),
  ]).then(() => undefined);
  return pending;
}

/**
 * Sets the image proxy prefix directly (tests). Automatically derives `/depth?u=` and `parallaxRoot`.
 */
export function setImageBase(prefix: string | null): void {
  base = prefix;
  if (prefix && prefix.includes("/img?u=")) {
    depthPrefix = prefix.replace("/img?u=", "/depth?u=");
    parallaxRoot = prefix.slice(0, prefix.indexOf("/img?u="));
  } else {
    depthPrefix = null;
    parallaxRoot = null;
  }
  pending = Promise.resolve();
}

/**
 * Overrides the depth-map proxy prefix directly (tests).
 */
export function setDepthBase(prefix: string | null): void {
  depthPrefix = prefix;
}

/**
 * Overrides the `.anlp` parallax server root directly (tests).
 */
export function setParallaxBase(root: string | null): void {
  parallaxRoot = root;
}

/**
 * Normalises a potentially protocol-relative URL (`//...`) into `https://...`.
 */
export function normalizeRemoteUrl(url: string | null | undefined): string {
  if (!url) return "";
  return url.startsWith("//") ? `https:${url}` : url;
}

/**
 * Converts a remote image URL into the proxied one.
 */
export function imgSrc(url: string | null | undefined): string {
  const abs = normalizeRemoteUrl(url);
  if (!abs) return "";
  if (!base || !abs.startsWith("https://")) return abs;
  return base + encodeURIComponent(abs);
}

/** Query options for `.anlp` parallax endpoints. */
export interface ParallaxRouteOptions {
  onlyCached?: boolean;
  priority?: "high" | "low";
  upscale?: boolean;
  preferGpu?: boolean;
  mode?: string;
}

function appendParallaxOpts(sep: string, opts?: ParallaxRouteOptions): string {
  const parts: string[] = [];
  if (opts?.onlyCached) parts.push("only_cached=true");
  if (opts?.priority) parts.push(`priority=${opts.priority}`);
  if (opts?.upscale) parts.push("upscale=true");
  if (opts?.preferGpu !== undefined) parts.push(`prefer_gpu=${opts.preferGpu}`);
  if (opts?.mode) parts.push(`mode=${encodeURIComponent(opts.mode)}`);
  return parts.length ? sep + parts.join("&") : "";
}

/**
 * Builds the `.anlp` v2 parallax pack endpoint URL for a remote cover image.
 */
export function parallaxPackSrc(url: string | null | undefined, opts?: ParallaxRouteOptions): string {
  const abs = normalizeRemoteUrl(url);
  if (!abs || !parallaxRoot || !abs.startsWith("https://")) return "";
  return `${parallaxRoot}/parallax?u=${encodeURIComponent(abs)}${appendParallaxOpts("&", opts)}`;
}

/**
 * Builds the `.anlp` v2 parallax pack endpoint URL for a cached episode thumbnail (`thumb_{id}`).
 */
export function parallaxThumbSrc(episodeId: number, opts?: ParallaxRouteOptions): string {
  if (!parallaxRoot || !(episodeId > 0)) return "";
  return `${parallaxRoot}/parallax-thumb/${episodeId}${appendParallaxOpts("?", opts)}`;
}

/**
 * Builds the `POST` endpoint URL for live paused `<video>` frame 3D parallax.
 */
export function parallaxFrameSrc(preferGpu = true): string {
  if (!parallaxRoot) return "";
  return `${parallaxRoot}/parallax-frame?prefer_gpu=${preferGpu}`;
}

/**
 * Legacy grayscale PNG depth-map endpoint URL.
 */
export function depthSrc(url: string | null | undefined, opts?: { onlyCached?: boolean; priority?: "high" | "low" }): string {
  const abs = normalizeRemoteUrl(url);
  if (!abs || !depthPrefix || !abs.startsWith("https://")) return "";
  let out = depthPrefix + encodeURIComponent(abs);
  if (opts?.onlyCached) out += "&only_cached=true";
  if (opts?.priority) out += `&priority=${opts.priority}`;
  return out;
}

/**
 * Direct (non-proxied) URL of a remote image.
 */
export function directSrc(url: string | null | undefined): string {
  return normalizeRemoteUrl(url);
}
