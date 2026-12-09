/**
 * Query-string serialisation compatible with the Laravel backend of lib.social.
 * @module query
 */

/** Primitive accepted as a query value. */
export type QueryPrimitive = string | number | boolean;

/** Query parameters; arrays are serialised as `key[]=a&key[]=b`, booleans as `1`/`0`, nullish values are skipped. */
export type QueryParams = Record<string, QueryPrimitive | QueryPrimitive[] | null | undefined>;

/**
 * Serialise params to a query string (without the leading `?`).
 * @param params Parameters to encode.
 * @returns Encoded string, empty when nothing to encode.
 */
export function buildQuery(params: QueryParams | undefined): string {
  if (!params) return "";
  const parts: string[] = [];
  const enc = (v: QueryPrimitive): string =>
    encodeURIComponent(typeof v === "boolean" ? (v ? "1" : "0") : String(v));
  for (const [key, value] of Object.entries(params)) {
    if (value === undefined || value === null) continue;
    if (Array.isArray(value)) {
      for (const v of value) parts.push(`${encodeURIComponent(key)}[]=${enc(v)}`);
    } else {
      parts.push(`${encodeURIComponent(key)}=${enc(value)}`);
    }
  }
  return parts.join("&");
}
