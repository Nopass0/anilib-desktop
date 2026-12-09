/**
 * Resolving a playable/downloadable direct source for an episode.
 * @module source
 */
import { isDirect, maxQuality, pickQuality, rankPlayers, type SourcePrefs } from "./player";
import type { Episode, Player, VideoQuality } from "./types";

/** A concrete file to play/download. */
export interface ResolvedSource {
  player: Player;
  quality: VideoQuality;
  /** Absolute CDN URL. */
  url: string;
}

/** Dependencies (injectable for tests). */
export interface SourceDeps {
  /** Loads an episode with players. */
  episode: (id: number) => Promise<Episode>;
  /** Resolves a relative href into an absolute URL. */
  resolve: (domain: string | null, href: string) => Promise<string>;
}

/**
 * Finds the best direct (own-CDN) source of an episode.
 * @param deps Loaders.
 * @param episodeId Episode id.
 * @param prefs Team / translation preferences.
 * @param quality Preferred height or `"max"`.
 * @returns Source or `null` when the episode only has iframe players.
 */
export async function resolveDirect(deps: SourceDeps, episodeId: number, prefs: SourcePrefs, quality: number | "max"): Promise<ResolvedSource | null> {
  const ep = await deps.episode(episodeId);
  const player = rankPlayers(ep.players ?? [], prefs).find(isDirect);
  if (!player || !player.video) return null;
  const q = quality === "max" ? maxQuality(player.video.quality) : pickQuality(player.video.quality, quality);
  if (!q) return null;
  return { player, quality: q, url: await deps.resolve(player.video_domain, q.href) };
}
