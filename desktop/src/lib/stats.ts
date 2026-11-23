/**
 * Watch statistics computed from the local history (one entry per episode). Watched time is the
 * furthest position reached in each episode, so it is an estimate ("≈").
 * @module stats
 */
import type { WatchEntry } from "./types";

/** Aggregated time of one title. */
export interface TitleStat {
  animeId: number;
  slugUrl: string;
  title: string;
  cover: string | null;
  /** Seconds watched. */
  seconds: number;
  /** Episodes finished. */
  finished: number;
  /** Last activity (unix ms). */
  lastAt: number;
}

/** One day of the activity heatmap. */
export interface DayCell {
  /** Local date key `YYYY-MM-DD`. */
  key: string;
  /** Start of the day (unix ms). */
  date: number;
  /** Seconds watched that day. */
  seconds: number;
}

/** Full statistics. */
export interface WatchStats {
  /** Seconds watched in total. */
  totalSeconds: number;
  /** Episodes started. */
  episodes: number;
  /** Episodes finished. */
  finished: number;
  /** Distinct titles. */
  titles: number;
  /** Days with any activity. */
  activeDays: number;
  /** Current streak of consecutive active days (ending today or yesterday). */
  streak: number;
  /** Longest streak. */
  bestStreak: number;
  /** Seconds watched in the last 7 days. */
  weekSeconds: number;
  /** Seconds per hour of day (0..23), by the time of the last update. */
  byHour: number[];
  /** Seconds per weekday, Monday first. */
  byWeekday: number[];
  /** Titles by watched time, descending. */
  top: TitleStat[];
  /** Heatmap cells, oldest first, `weeks * 7` days ending on the current week's Sunday. */
  heatmap: DayCell[];
}

/** One day in ms. */
const DAY = 86_400_000;

/**
 * Whether an episode counts as finished (mirrors Rust `WatchEntry::finished`).
 * @param e Entry.
 */
export function isFinished(e: Pick<WatchEntry, "position" | "duration">): boolean {
  return e.duration > 0 && (e.position / e.duration >= 0.9 || e.duration - e.position < 120);
}

/**
 * Local `YYYY-MM-DD` key of a timestamp.
 * @param ms Unix ms.
 */
export function dayKey(ms: number): string {
  const d = new Date(ms);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

/**
 * Local midnight of a timestamp.
 * @param ms Unix ms.
 */
function startOfDay(ms: number): number {
  const d = new Date(ms);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
}

/**
 * Seconds watched in one entry (position clamped to the duration).
 * @param e Entry.
 */
export function watchedSeconds(e: Pick<WatchEntry, "position" | "duration">): number {
  const p = Math.max(0, e.position || 0);
  return e.duration > 0 ? Math.min(p, e.duration) : p;
}

/**
 * Computes statistics.
 * @param entries History entries.
 * @param now Current time (tests).
 * @param weeks Heatmap length in weeks.
 */
export function computeStats(entries: readonly WatchEntry[], now: number = Date.now(), weeks = 20): WatchStats {
  const perDay = new Map<string, number>();
  const perTitle = new Map<number, TitleStat>();
  const byHour = Array.from({ length: 24 }, () => 0);
  const byWeekday = Array.from({ length: 7 }, () => 0);
  let total = 0;
  let finished = 0;
  let week = 0;
  for (const e of entries) {
    const sec = watchedSeconds(e);
    total += sec;
    const done = isFinished(e);
    if (done) finished++;
    const k = dayKey(e.updatedAt);
    perDay.set(k, (perDay.get(k) ?? 0) + sec);
    const d = new Date(e.updatedAt);
    byHour[d.getHours()]! += sec;
    byWeekday[(d.getDay() + 6) % 7]! += sec;
    if (now - e.updatedAt < 7 * DAY) week += sec;
    const t = perTitle.get(e.animeId) ?? { animeId: e.animeId, slugUrl: e.slugUrl, title: e.title, cover: e.cover, seconds: 0, finished: 0, lastAt: 0 };
    t.seconds += sec;
    if (done) t.finished++;
    if (e.updatedAt > t.lastAt) {
      t.lastAt = e.updatedAt;
      t.cover = e.cover ?? t.cover;
      t.title = e.title || t.title;
    }
    perTitle.set(e.animeId, t);
  }

  // Streaks over active days.
  const days = [...perDay.keys()].map((k) => {
    const [y, m, d] = k.split("-").map(Number) as [number, number, number];
    return new Date(y, m - 1, d).getTime();
  });
  days.sort((a, b) => a - b);
  let best = 0;
  let run = 0;
  let prev = Number.NaN;
  for (const d of days) {
    // Round to whole days to survive DST shifts.
    run = Math.round((d - prev) / DAY) === 1 ? run + 1 : 1;
    best = Math.max(best, run);
    prev = d;
  }
  const today = startOfDay(now);
  const last = days[days.length - 1];
  const streak = last !== undefined && Math.round((today - last) / DAY) <= 1 ? run : 0;

  // Heatmap: full weeks (Monday..Sunday) ending with the current week.
  const dow = (new Date(today).getDay() + 6) % 7;
  const end = today + (6 - dow) * DAY;
  const heatmap: DayCell[] = [];
  for (let i = weeks * 7 - 1; i >= 0; i--) {
    const date = startOfDay(end - i * DAY + DAY / 2);
    const key = dayKey(date);
    heatmap.push({ key, date, seconds: perDay.get(key) ?? 0 });
  }

  return {
    totalSeconds: total,
    episodes: entries.length,
    finished,
    titles: perTitle.size,
    activeDays: perDay.size,
    streak,
    bestStreak: best,
    weekSeconds: week,
    byHour,
    byWeekday,
    top: [...perTitle.values()].sort((a, b) => b.seconds - a.seconds),
    heatmap,
  };
}

/**
 * Human-readable duration ("3 д 4 ч", "5 ч 12 мин", "18 мин").
 * @param sec Seconds.
 */
export function formatDuration(sec: number): string {
  const m = Math.round(sec / 60);
  if (m < 60) return `${m} мин`;
  const h = Math.floor(m / 60);
  if (h < 48) return `${h} ч ${m % 60} мин`;
  return `${Math.floor(h / 24)} д ${h % 24} ч`;
}

/**
 * Heat level 0..4 of a day relative to the busiest day.
 * @param sec Seconds that day.
 * @param max Busiest day seconds.
 */
export function heatLevel(sec: number, max: number): number {
  if (sec <= 0 || max <= 0) return 0;
  return Math.min(4, Math.max(1, Math.ceil((sec / max) * 4)));
}
