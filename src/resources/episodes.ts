/**
 * Episodes, players and watch links.
 * @module resources/episodes
 */
import type { HttpClient } from "../http.ts";
import type { Episode } from "../types.ts";

/** Episode endpoints. */
export class EpisodesApi {
  /** @param http Shared transport. */
  constructor(private readonly http: HttpClient) {}

  /**
   * List all released episodes of a title (without players).
   * @param animeId Numeric title id.
   * @returns Episodes ordered by release.
   */
  async list(animeId: number): Promise<Episode[]> {
    return (await this.http.get<Episode[]>("/episodes", { anime_id: animeId })).data;
  }

  /**
   * Get one episode including all its players (Animelib CDN / Kodik embeds, dubbing teams, views).
   * @param episodeId Episode id.
   */
  async get(episodeId: number): Promise<Episode> {
    return (await this.http.get<Episode>(`/episodes/${episodeId}`)).data;
  }

  /**
   * Build the website URL to watch a title (optionally a specific episode).
   * @param slugUrl Title `slug_url`.
   * @param episodeId Optional episode id.
   * @param lang Site language prefix (default `ru`).
   * @returns Absolute URL.
   */
  watchUrl(slugUrl: string, episodeId?: number, lang = "ru"): string {
    const base = `${this.http.siteUrl}/${lang}/anime/${slugUrl}/watch`;
    return episodeId !== undefined ? `${base}?episode=${episodeId}` : base;
  }

  /**
   * Build the website URL of a title page.
   * @param slugUrl Title `slug_url`.
   * @param lang Language prefix.
   */
  titleUrl(slugUrl: string, lang = "ru"): string {
    return `${this.http.siteUrl}/${lang}/anime/${slugUrl}`;
  }
}
