/**
 * Display helpers: names, numbers, durations, dates, Russian plurals.
 * All functions are pure and covered by `format.test.ts`.
 * @module format
 */
import type { AnimeSummary, Episode } from "./types";

/**
 * Best display name of a title (Russian → English → original).
 * @param t Title.
 * @returns Non-empty name.
 */
export function titleName(t: Pick<AnimeSummary, "rus_name" | "eng_name" | "name">): string {
  return t.rus_name?.trim() || t.eng_name?.trim() || t.name;
}

/**
 * Secondary name shown under the main one (original/English when different).
 * @param t Title.
 * @returns Alternative name or `null`.
 */
export function altName(t: Pick<AnimeSummary, "rus_name" | "eng_name" | "name">): string | null {
  const main = titleName(t);
  const alt = [t.name, t.eng_name].find((n) => n && n.trim() && n.trim() !== main);
  return alt ?? null;
}

/**
 * Picks the Russian plural form.
 * @param n Count.
 * @param forms `[one, few, many]`, e.g. `["серия", "серии", "серий"]`.
 * @returns Matching form.
 */
export function plural(n: number, forms: readonly [string, string, string]): string {
  const a = Math.abs(n) % 100;
  const b = a % 10;
  if (a > 10 && a < 20) return forms[2];
  if (b > 1 && b < 5) return forms[1];
  if (b === 1) return forms[0];
  return forms[2];
}

/**
 * Formats bytes as KB/MB/GB.
 * @param bytes Byte count.
 * @returns E.g. `"1.4 ГБ"`.
 */
export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 Б";
  const units = ["Б", "КБ", "МБ", "ГБ", "ТБ"] as const;
  const i = Math.min(units.length - 1, Math.floor(Math.log(bytes) / Math.log(1024)));
  const v = bytes / 1024 ** i;
  return `${v >= 100 || i === 0 ? Math.round(v) : v.toFixed(1)} ${units[i]}`;
}

/**
 * Formats seconds as `m:ss` or `h:mm:ss`.
 * @param sec Seconds (negative/NaN → `0:00`).
 * @returns Clock string.
 */
export function formatTime(sec: number): string {
  if (!Number.isFinite(sec) || sec < 0) sec = 0;
  const s = Math.floor(sec % 60);
  const m = Math.floor((sec / 60) % 60);
  const h = Math.floor(sec / 3600);
  const ss = String(s).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}

/**
 * Label of an episode: `"Серия 5"`, `"Серия 5 · Название"`, season-aware when needed.
 * @param ep Episode.
 * @param withSeason Prefix the season when it is not 1.
 * @returns Label.
 */
export function episodeLabel(ep: Pick<Episode, "number" | "name" | "season">, withSeason = false): string {
  const season = withSeason && ep.season && ep.season !== "1" ? `S${ep.season} · ` : "";
  const name = ep.name?.trim() ? ` · ${ep.name.trim()}` : "";
  return `${season}Серия ${ep.number}${name}`;
}

/**
 * Average score as a number (0 when missing).
 * @param t Title.
 */
export function scoreOf(t: Pick<AnimeSummary, "rating">): number {
  const v = Number.parseFloat(t.rating?.average ?? "");
  return Number.isFinite(v) ? v : 0;
}

/**
 * Human day bucket for the feed.
 * @param iso ISO timestamp.
 * @param now Reference time (injectable for tests).
 * @returns `"Сегодня"`, `"Вчера"` or a date like `"3 ноября"`.
 */
export function dayBucket(iso: string | null | undefined, now: Date = new Date()): string {
  if (!iso) return "Ранее";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "Ранее";
  const startOf = (x: Date): number => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((startOf(now) - startOf(d)) / 86_400_000);
  if (diff <= 0) return "Сегодня";
  if (diff === 1) return "Вчера";
  return d.toLocaleDateString("ru-RU", { day: "numeric", month: "long", ...(d.getFullYear() !== now.getFullYear() ? { year: "numeric" } : {}) });
}

/**
 * Short relative time: `"5 мин назад"`, `"3 ч назад"`, `"2 дн назад"`.
 * @param iso ISO timestamp.
 * @param now Reference time.
 */
export function timeAgo(iso: string | null | undefined, now: Date = new Date()): string {
  if (!iso) return "";
  const t = new Date(iso).getTime();
  if (Number.isNaN(t)) return "";
  const min = Math.max(0, Math.floor((now.getTime() - t) / 60_000));
  if (min < 1) return "только что";
  if (min < 60) return `${min} мин назад`;
  const h = Math.floor(min / 60);
  if (h < 24) return `${h} ч назад`;
  return `${Math.floor(h / 24)} дн назад`;
}

/**
 * Groups items by {@link dayBucket}, preserving order.
 * @param items Items.
 * @param dateOf Extracts the ISO date of an item.
 * @param now Reference time.
 * @returns Array of `[bucket, items]`.
 */
export function groupByDay<T>(items: readonly T[], dateOf: (t: T) => string | null | undefined, now: Date = new Date()): Array<[string, T[]]> {
  const out: Array<[string, T[]]> = [];
  for (const item of items) {
    const key = dayBucket(dateOf(item), now);
    const last = out[out.length - 1];
    if (last && last[0] === key) last[1].push(item);
    else out.push([key, [item]]);
  }
  return out;
}

/**
 * Compares episode numbers numerically (`"2" < "10"`, `"12.5"` between 12 and 13).
 * @param a First number string.
 * @param b Second number string.
 */
export function compareEpisodeNumbers(a: string, b: string): number {
  return (Number.parseFloat(a) || 0) - (Number.parseFloat(b) || 0);
}
