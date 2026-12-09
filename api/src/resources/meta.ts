/**
 * Dictionaries (genres, tags, types …) with caching and name lookup.
 * @module resources/meta
 */
import type { HttpClient } from "../http.ts";
import { ANIME_SITE_ID, type Constants, type Genre } from "../types.ts";

/** Which dictionaries `/constants` can return. */
export type ConstantField = "genres" | "tags" | "types" | "status" | "scanlateStatus" | "ageRestriction" | "format" | "imageServers" | "videoServers";

/** Dictionary endpoints. Results are cached for the lifetime of the object. */
export class MetaApi {
  private cache = new Map<string, Constants>();

  /** @param http Shared transport. */
  constructor(private readonly http: HttpClient) {}

  /**
   * Fetch raw dictionaries.
   * @param fields Dictionaries to load.
   * @returns Constants object with only the requested keys.
   */
  async constants(fields: ConstantField[]): Promise<Constants> {
    const key = [...fields].sort().join(",");
    const hit = this.cache.get(key);
    if (hit) return hit;
    const res = await this.http.get<Constants>("/constants", { fields });
    this.cache.set(key, res.data);
    return res.data;
  }

  /** @returns Genres available on the anime site. */
  async genres(): Promise<Genre[]> {
    return ((await this.constants(["genres"])).genres ?? []).filter((g) => g.site_ids.includes(ANIME_SITE_ID));
  }

  /** @returns Tags available on the anime site. */
  async tags(): Promise<Genre[]> {
    return ((await this.constants(["tags"])).tags ?? []).filter((g) => g.site_ids.includes(ANIME_SITE_ID));
  }

  /**
   * Resolve genre names (case-insensitive, Russian) to ids.
   * @param names Genre names such as `["Фэнтези", "Драма"]`.
   * @returns Matching ids.
   * @throws {Error} when a name is unknown.
   */
  async genreIds(names: string[]): Promise<number[]> {
    const all = await this.genres();
    return names.map((n) => {
      const g = all.find((x) => x.name.toLowerCase() === n.toLowerCase());
      if (!g) throw new Error(`Unknown genre "${n}". Known: ${all.map((x) => x.name).join(", ")}`);
      return g.id;
    });
  }

  /**
   * Resolve tag names to ids.
   * @param names Tag names.
   */
  async tagIds(names: string[]): Promise<number[]> {
    const all = await this.tags();
    return names.map((n) => {
      const g = all.find((x) => x.name.toLowerCase() === n.toLowerCase());
      if (!g) throw new Error(`Unknown tag "${n}"`);
      return g.id;
    });
  }
}
