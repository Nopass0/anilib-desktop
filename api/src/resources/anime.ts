/**
 * Catalog search, title details and related lists.
 * @module resources/anime
 */
import type { HttpClient, ApiResponse } from "../http.ts";
import type { QueryParams } from "../query.ts";
import type {
  AnimeDetails, AnimeInclude, AnimeSummary, CatalogInclude, Page, PageMeta,
  RelatedEntry, Review, SimilarEntry,
} from "../types.ts";

/** Sort keys supported by the catalog. */
export type SortBy =
  | "rating_score" // popularity
  | "rate_avg" // rating
  | "views"
  | "episodes_count"
  | "releaseDate"
  | "last_episode_at" // last update
  | "created_at"
  | "name"
  | "rus_name";

/** Sort direction. */
export type SortType = "asc" | "desc";

/** Well-known title status ids (`status[]` filter). */
export const TitleStatusId = { Ongoing: 1, Finished: 2, Announced: 3 } as const;
/** Well-known release-state ids (`scanlate_status[]` filter). */
export const ReleaseStatusId = { Announced: 5, Airing: 6, Released: 7 } as const;
/** Well-known title type ids (`types[]` filter). */
export const TypeId = { TV: 16, Movie: 17, Short: 18, Special: 19, OVA: 20, ONA: 21, Clip: 22 } as const;
/** Age restriction ids as used by titles (`caution[]` filter). */
export const AgeId = { "6+": 1, "12+": 2, "16+": 3, "18+": 4, "18+RX": 5 } as const;

/**
 * Catalog filter. All fields are optional and combine with AND.
 * Names are camelCase; they are mapped to the server's snake_case parameters by {@link catalogParams}.
 */
export interface CatalogFilter {
  /** Free-text search over all names (Russian / English / romaji). */
  q?: string;
  /** 1-based page (default 1). The server returns 60 items per page. */
  page?: number;
  sortBy?: SortBy;
  sortType?: SortType;
  /** Format ids, see {@link TypeId}. */
  types?: number[];
  /** Status ids, see {@link TitleStatusId}: ongoing / finished / announced. */
  status?: number[];
  /** Release-state ids, see {@link ReleaseStatusId}. */
  scanlateStatus?: number[];
  /** Include only titles having ALL (or ANY with `genresSoftSearch`) of these genre ids. */
  genres?: number[];
  /** Exclude titles with any of these genre ids. */
  genresExclude?: number[];
  /** Match any selected genre instead of all. */
  genresSoftSearch?: boolean;
  tags?: number[];
  tagsExclude?: number[];
  tagsSoftSearch?: boolean;
  /** Age restriction ids, see {@link AgeId}. */
  ageRestriction?: number[];
  /** Release year range (inclusive). */
  yearMin?: number;
  yearMax?: number;
  /** Episode count range. */
  episodesMin?: number;
  episodesMax?: number;
  /** Average score range 0–10. */
  ratingMin?: number;
  ratingMax?: number;
  /** Minimal / maximal number of votes. */
  votesMin?: number;
  votesMax?: number;
  /** Only titles in these of the authenticated user's bookmark folders. */
  bookmarks?: number[];
  /** Exclude titles that are in these bookmark folders (authenticated). */
  bookmarksExclude?: number[];
  /** Stable-order seed from a previous page. */
  seed?: string;
  /** Extra blocks to include in every item. */
  include?: CatalogInclude[];
}

/**
 * Convert a {@link CatalogFilter} to wire query parameters.
 * @param f Filter.
 * @returns Query parameters ready for {@link HttpClient.get}.
 */
export function catalogParams(f: CatalogFilter = {}): QueryParams {
  return {
    q: f.q,
    page: f.page ?? 1,
    sort_by: f.sortBy,
    sort_type: f.sortType,
    "types": f.types,
    status: f.status,
    scanlate_status: f.scanlateStatus,
    genres: f.genres,
    genres_exclude: f.genresExclude,
    genres_soft_search: f.genresSoftSearch,
    tags: f.tags,
    tags_exclude: f.tagsExclude,
    tags_soft_search: f.tagsSoftSearch,
    caution: f.ageRestriction,
    year_min: f.yearMin,
    year_max: f.yearMax,
    episodes_min: f.episodesMin,
    episodes_max: f.episodesMax,
    rating_min: f.ratingMin,
    rating_max: f.ratingMax,
    rate_min: f.votesMin,
    rate_max: f.votesMax,
    bookmarks: f.bookmarks,
    bookmarks_exclude: f.bookmarksExclude,
    seed: f.seed,
    fields: f.include,
  };
}

/**
 * Normalise a list envelope into a {@link Page}.
 * @param res Raw envelope.
 * @param fallbackPage Page that was requested.
 */
export function toPage<T>(res: ApiResponse<T[]>, fallbackPage: number): Page<T> {
  const meta: PageMeta = res.meta ?? {};
  const hasNext = meta.has_next_page ?? (res.links ? Boolean(res.links.next) : Boolean(meta.next_page_url));
  const page: Page<T> = { items: res.data, page: meta.current_page ?? meta.page ?? fallbackPage, hasNext, meta };
  if (meta.seed) page.seed = meta.seed;
  return page;
}

/** Options for multi-page collection helpers. */
export interface IterateOptions {
  /** Stop after this many pages (default: unlimited). */
  maxPages?: number;
  /** Stop after this many items (default: unlimited). */
  maxItems?: number;
}

/** Catalog and title endpoints. */
export class AnimeApi {
  /** @param http Shared transport. */
  constructor(private readonly http: HttpClient) {}

  /**
   * Search the catalog (one page, 60 items).
   * @param filter Filter / sorting / paging.
   * @returns Page of title summaries with cover, status, rating, release date.
   * @example
   * const p = await lib.anime.search({ q: "frieren" });
   */
  async search(filter: CatalogFilter = {}): Promise<Page<AnimeSummary>> {
    const res = await this.http.get<AnimeSummary[]>("/anime", catalogParams(filter));
    return toPage(res, filter.page ?? 1);
  }

  /**
   * Lazily iterate over catalog pages, following the `seed` so the order stays stable.
   * @param filter Filter (its `page` is the starting page).
   * @param opts Limits.
   * @yields One {@link Page} at a time.
   */
  async *pages(filter: CatalogFilter = {}, opts: IterateOptions = {}): AsyncGenerator<Page<AnimeSummary>, void, void> {
    let page = filter.page ?? 1;
    let seed = filter.seed;
    let count = 0;
    let items = 0;
    for (;;) {
      const p = await this.search({ ...filter, page, ...(seed ? { seed } : {}) });
      yield p;
      count++;
      items += p.items.length;
      seed = p.seed ?? seed;
      if (!p.hasNext || p.items.length === 0) return;
      if (opts.maxPages !== undefined && count >= opts.maxPages) return;
      if (opts.maxItems !== undefined && items >= opts.maxItems) return;
      page++;
    }
  }

  /**
   * Iterate over individual titles across pages.
   * @param filter Filter.
   * @param opts Limits.
   * @yields Each title in order.
   */
  async *iterate(filter: CatalogFilter = {}, opts: IterateOptions = {}): AsyncGenerator<AnimeSummary, void, void> {
    let n = 0;
    for await (const p of this.pages(filter, opts)) {
      for (const it of p.items) {
        yield it;
        if (opts.maxItems !== undefined && ++n >= opts.maxItems) return;
      }
    }
  }

  /**
   * Collect titles from several pages into an array.
   * @param filter Filter.
   * @param opts Limits (set at least one for broad filters!).
   * @returns Array of titles.
   */
  async collect(filter: CatalogFilter = {}, opts: IterateOptions = {}): Promise<AnimeSummary[]> {
    const out: AnimeSummary[] = [];
    for await (const it of this.iterate(filter, opts)) out.push(it);
    return out;
  }

  /**
   * Fetch a title by its `slug_url` (`"<id>--<slug>"`) or numeric id.
   * @param slugOrId `slug_url` or id.
   * @param include Extra blocks (default: summary, genres, tags, authors, publisher, teams, otherNames, background, rate, releaseDate, episodesSchedule).
   * @returns Detailed title info.
   */
  async get(
    slugOrId: string | number,
    include: AnimeInclude[] = [
      "summary", "genres", "tags", "authors", "publisher", "teams", "otherNames", "background",
      "rate", "rate_avg", "releaseDate", "episodesSchedule", "moderated",
    ],
  ): Promise<AnimeDetails> {
    const res = await this.http.get<AnimeDetails>(`/anime/${encodeURIComponent(String(slugOrId))}`, { fields: include });
    return res.data;
  }

  /**
   * Titles marked "similar" by users.
   * @param slugOrId Title `slug_url` or id.
   */
  async similar(slugOrId: string | number): Promise<SimilarEntry[]> {
    return (await this.http.get<SimilarEntry[]>(`/anime/${encodeURIComponent(String(slugOrId))}/similar`)).data;
  }

  /**
   * Related titles: sequels, prequels, sources (manga), spin-offs.
   * @param slugOrId Title `slug_url` or id.
   */
  async relations(slugOrId: string | number): Promise<RelatedEntry[]> {
    return (await this.http.get<RelatedEntry[]>(`/anime/${encodeURIComponent(String(slugOrId))}/relations`)).data;
  }

  /**
   * Reviews written for a title.
   * @param animeId Numeric title id.
   * @param page Page number.
   */
  async reviews(animeId: number, page = 1): Promise<Page<Review>> {
    const res = await this.http.get<Review[]>("/reviews", { anime_id: animeId, page });
    return toPage(res, page);
  }

  /**
   * Latest episode releases across the site ("Recent updates" feed). Items carry
   * `last_item_at` and `metadata.latest_items` with new episodes and their players.
   * @param page Page number.
   */
  async latestUpdates(page = 1): Promise<Page<AnimeSummary>> {
    const res = await this.http.get<AnimeSummary[]>("/latest-updates", { page });
    return toPage(res, page);
  }
}
