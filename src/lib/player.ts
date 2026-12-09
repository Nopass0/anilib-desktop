/**
 * Player decision helpers: choosing a source, quality, next episodes and keyboard shortcuts.
 * @module player
 */
import { compareEpisodeNumbers } from "./format";
import type { Episode, Player, VideoQuality } from "./types";

/** User preferences relevant to source selection. */
export interface SourcePrefs {
  team: string | null;
  translationType: number | null;
}

/**
 * Whether the player is our own CDN (direct mp4: proxy, OCR, downloads available).
 * @param p Player.
 */
export function isDirect(p: Player): boolean {
  return p.player === "Animelib" && (p.video?.quality.length ?? 0) > 0;
}

/**
 * Orders players: direct first, then preferred team, preferred translation type, then views.
 * @param players All players of an episode.
 * @param prefs Preferences.
 * @returns Sorted copy.
 */
export function rankPlayers(players: readonly Player[], prefs: SourcePrefs): Player[] {
  const score = (p: Player): number =>
    (isDirect(p) ? 1000 : 0) +
    (prefs.team && p.team?.name === prefs.team ? 500 : 0) +
    (prefs.translationType !== null && p.translation_type?.id === prefs.translationType ? 200 : 0) +
    Math.min(150, Math.log10(1 + p.views) * 30);
  return [...players].sort((a, b) => score(b) - score(a));
}

/**
 * Picks the quality closest to the preference (never above it when possible).
 * @param qualities Available variants.
 * @param preferred Preferred height (e.g. 1080).
 * @returns Chosen variant or `null` when empty.
 */
export function pickQuality(qualities: readonly VideoQuality[], preferred: number): VideoQuality | null {
  if (!qualities.length) return null;
  const sorted = [...qualities].sort((a, b) => b.quality - a.quality);
  return sorted.find((q) => q.quality <= preferred) ?? sorted[sorted.length - 1] ?? null;
}

/**
 * Best quality variant.
 * @param qualities Variants.
 */
export function maxQuality(qualities: readonly VideoQuality[]): VideoQuality | null {
  return qualities.reduce<VideoQuality | null>((best, q) => (!best || q.quality > best.quality ? q : best), null);
}

/**
 * Episodes following `currentId` in watch order.
 * @param episodes All episodes.
 * @param currentId Current episode id.
 * @param count How many.
 * @returns Next episodes.
 */
export function nextEpisodes(episodes: readonly Episode[], currentId: number, count: number): Episode[] {
  const ordered = sortEpisodes(episodes);
  const i = ordered.findIndex((e) => e.id === currentId);
  return i < 0 ? [] : ordered.slice(i + 1, i + 1 + count);
}

/**
 * Previous episode.
 * @param episodes All episodes.
 * @param currentId Current episode id.
 */
export function prevEpisode(episodes: readonly Episode[], currentId: number): Episode | null {
  const ordered = sortEpisodes(episodes);
  const i = ordered.findIndex((e) => e.id === currentId);
  return i > 0 ? (ordered[i - 1] ?? null) : null;
}

/**
 * Sorts by `item_number` when present, else by season + number.
 * @param episodes Episodes.
 */
export function sortEpisodes(episodes: readonly Episode[]): Episode[] {
  return [...episodes].sort((a, b) => {
    if (a.item_number !== null && b.item_number !== null) return a.item_number - b.item_number;
    return compareEpisodeNumbers(a.season, b.season) || compareEpisodeNumbers(a.number, b.number);
  });
}

/** Actions bound to keys. */
export type PlayerAction =
  | "togglePlay" | "back10" | "fwd10" | "back5" | "fwd5" | "volUp" | "volDown" | "mute" | "fullscreen" | "next" | "prev"
  | "skip" | "ocr" | "screenshot" | "slower" | "faster" | "frameBack" | "frameFwd" | "pip" | "checkpoint" | "theater" | "lights"
  | "clip" | "clipStart" | "clipEnd" | "clipKey" | "clipAdd" | "subs";

/**
 * Maps a keyboard event to a player action.
 * @param e Key and modifier state.
 * @returns Action or `null` (unbound / modifier pressed / typing in an input).
 */
export function keyToAction(e: { key: string; ctrlKey?: boolean; metaKey?: boolean; altKey?: boolean; shiftKey?: boolean; targetIsInput?: boolean }): PlayerAction | null {
  if (e.ctrlKey || e.metaKey || e.altKey || e.targetIsInput) return null;
  const k = e.key.length === 1 ? e.key.toLowerCase() : e.key;
  if (e.shiftKey && k === "N") return "next";
  if (e.shiftKey && k === "P") return "prev";
  const map: Record<string, PlayerAction> = {
    " ": "togglePlay", k: "togglePlay", л: "togglePlay",
    j: "back10", о: "back10", l: "fwd10", д: "fwd10",
    ArrowLeft: "back5", ArrowRight: "fwd5", ArrowUp: "volUp", ArrowDown: "volDown",
    m: "mute", ь: "mute", f: "fullscreen", а: "fullscreen", "\\": "lights",
    n: "next", т: "next", p: "prev", з: "prev",
    s: "skip", ы: "skip", t: "ocr", е: "ocr", c: "screenshot", с: "screenshot",
    "[": "slower", х: "slower", "]": "faster", ъ: "faster",
    ",": "frameBack", б: "frameBack", ".": "frameFwd", ю: "frameFwd", i: "pip", ш: "pip",
    b: "checkpoint", и: "checkpoint", w: "theater", ц: "theater",
    x: "clip", ч: "clip", q: "clipStart", й: "clipStart", e: "clipEnd", у: "clipEnd", g: "clipKey", п: "clipKey", a: "clipAdd", ф: "clipAdd", v: "subs", м: "subs",
  };
  return map[k] ?? null;
}

/**
 * Human label of a quality variant ("4K", "1080p" …). Odd heights from cropped encodes
 * (1036, 690 …) are mapped to the nearest standard class.
 * @param q Vertical resolution.
 */
export function qualityLabel(q: number): string {
  if (q >= 2000) return "4K";
  if (q >= 1300) return "1440p";
  if (q >= 1000) return "1080p";
  if (q >= 650) return "720p";
  if (q >= 440) return "480p";
  return "360p";
}

/** Playback speeds offered in the menu. */
export const SPEEDS: readonly number[] = [0.5, 0.75, 1, 1.15, 1.25, 1.5, 1.75, 2];

/**
 * Next speed step.
 * @param current Current speed.
 * @param dir `1` faster / `-1` slower.
 */
export function stepSpeed(current: number, dir: 1 | -1): number {
  const i = SPEEDS.findIndex((s) => s >= current - 1e-6);
  const idx = Math.min(SPEEDS.length - 1, Math.max(0, (i < 0 ? SPEEDS.length - 1 : i) + dir));
  return SPEEDS[idx] ?? 1;
}

/**
 * Density of the player control bar for a player width.
 * @param width Player width in CSS px.
 * @returns 0 = every button visible, 1 = secondary actions folded into "⋯",
 *   2 = speed and quality folded as well.
 */
export function controlsDensity(width: number): 0 | 1 | 2 {
  if (width >= 900) return 0;
  if (width >= 560) return 1;
  return 2;
}
