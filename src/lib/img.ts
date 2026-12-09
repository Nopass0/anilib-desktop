/**
 * Image URL routing through the local Rust image proxy (disk cache, CDN headers).
 * @module img
 */
import { ipc } from "./ipc";

/** Proxy prefix (`http://127.0.0.1:<port>/<token>/img?u=`) once known. */
let base: string | null = null;
/** Pending initialisation shared by all callers. */
let pending: Promise<void> | null = null;

/**
 * Loads the proxy prefix from the backend (idempotent). Safe to call outside Tauri: on failure
 * images are loaded directly.
 * @returns Promise resolved when the prefix is known (or definitely unavailable).
 */
export function initImageProxy(): Promise<void> {
  pending ??= ipc
    .imageBase()
    .then((b) => {
      base = b;
    })
    .catch(() => {
      base = null;
    });
  return pending;
}

/**
 * Sets the prefix directly (tests).
 * @param prefix Prefix or `null` to disable proxying.
 */
export function setImageBase(prefix: string | null): void {
  base = prefix;
  pending = Promise.resolve();
}

/**
 * Converts a remote image URL into the proxied one.
 * @param url Remote URL (`https://cover.imglib.info/...`), relative or empty.
 * @returns Proxied URL, the original when proxying is unavailable, or `""` for empty input.
 */
export function imgSrc(url: string | null | undefined): string {
  if (!url) return "";
  const abs = url.startsWith("//") ? `https:${url}` : url;
  if (!base || !abs.startsWith("https://")) return abs;
  return base + encodeURIComponent(abs);
}

/**
 * Direct (non-proxied) URL of a remote image — used as a fallback when the proxy refuses or fails
 * (for example when the CDN moved to a host the proxy does not know yet).
 * @param url Remote URL.
 * @returns Absolute https URL or `""`.
 */
export function directSrc(url: string | null | undefined): string {
  if (!url) return "";
  return url.startsWith("//") ? `https:${url}` : url;
}
