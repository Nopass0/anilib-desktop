/**
 * Browser cookie export helpers (Cookie-Editor / EditThisCookie JSON format).
 * Cookies are optional: the API itself authenticates with an OAuth bearer token
 * (see {@link module:auth}); cookies are only forwarded for the DDoS-Guard layer and the web site.
 * @module cookies
 */
import { readFile } from "node:fs/promises";
import { AnimeLibError } from "./errors.ts";

/** One cookie in the browser-extension JSON export format. */
export interface CookieEntry {
  domain: string;
  name: string;
  value: string;
  path?: string;
  secure?: boolean;
  hostOnly?: boolean;
  httpOnly?: boolean;
  expirationDate?: number;
  [extra: string]: unknown;
}

/**
 * Parse cookies from a JSON string or an already parsed array.
 * @param input JSON text or array of cookie entries.
 * @returns Validated list of cookies.
 * @throws {AnimeLibError} when the input is not a cookie array.
 */
export function parseCookies(input: string | unknown[]): CookieEntry[] {
  const arr: unknown = typeof input === "string" ? JSON.parse(input) : input;
  if (!Array.isArray(arr)) throw new AnimeLibError("Cookies JSON must be an array of cookie objects");
  return arr.filter(
    (c): c is CookieEntry =>
      typeof c === "object" && c !== null && typeof (c as CookieEntry).name === "string" && typeof (c as CookieEntry).value === "string",
  );
}

/**
 * Load cookies from a JSON file.
 * @param path Path to the exported JSON.
 * @returns Parsed cookies.
 */
export async function loadCookiesFile(path: string): Promise<CookieEntry[]> {
  return parseCookies(await readFile(path, "utf8"));
}

/**
 * Build a `Cookie:` header value for a host, skipping expired and non-matching cookies.
 * @param cookies Cookie list.
 * @param host Target hostname, e.g. `v4.animelib.org`.
 * @returns Header value (`a=1; b=2`), empty when nothing matches.
 */
export function cookieHeader(cookies: CookieEntry[], host: string): string {
  const now = Date.now() / 1000;
  return cookies
    .filter((c) => {
      if (c.expirationDate !== undefined && c.expirationDate < now) return false;
      const d = c.domain.replace(/^\./, "");
      return host === d || (!c.hostOnly && host.endsWith("." + d));
    })
    .map((c) => `${c.name}=${c.value}`)
    .join("; ");
}
