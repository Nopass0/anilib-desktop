/**
 * Two-way mapping between the catalog filter and URL search params, so filters survive navigation
 * and can be bookmarked/shared inside the app.
 * @module catalogParams
 */
import type { CatalogFilter, SortBy } from "./types";

/** Sort options shown in the UI. */
export const SORT_OPTIONS: ReadonlyArray<{ value: SortBy; label: string }> = [
  { value: "rating_score", label: "Популярность" },
  { value: "rate_avg", label: "Рейтинг" },
  { value: "views", label: "Просмотры" },
  { value: "last_episode_at", label: "Обновление" },
  { value: "releaseDate", label: "Дата выхода" },
  { value: "created_at", label: "Дата добавления" },
  { value: "rus_name", label: "Название" },
];

const SORT_VALUES = new Set<string>(SORT_OPTIONS.map((o) => o.value));
const ARRAY_KEYS = ["types", "status", "genres", "genresExclude", "tags", "tagsExclude", "ageRestriction"] as const;
const NUMBER_KEYS = ["yearMin", "yearMax", "ratingMin", "votesMin"] as const;

/** Array-valued filter key. */
type ArrayKey = (typeof ARRAY_KEYS)[number];
/** Number-valued filter key. */
type NumberKey = (typeof NUMBER_KEYS)[number];

/**
 * Parses URL params into a filter (unknown/invalid values are ignored).
 * @param p URL search params.
 * @returns Filter without paging.
 */
export function filterFromParams(p: URLSearchParams): CatalogFilter {
  const f: CatalogFilter = {};
  const q = p.get("q")?.trim();
  if (q) f.q = q;
  const sort = p.get("sort");
  if (sort && SORT_VALUES.has(sort)) f.sortBy = sort as SortBy;
  const dir = p.get("dir");
  if (dir === "asc" || dir === "desc") f.sortType = dir;
  for (const k of ARRAY_KEYS) {
    const ids = (p.get(k) ?? "")
      .split(",")
      .map((s) => Number.parseInt(s, 10))
      .filter((n) => Number.isFinite(n));
    if (ids.length) f[k satisfies ArrayKey] = ids;
  }
  for (const k of NUMBER_KEYS) {
    const raw = p.get(k);
    const v = raw === null ? Number.NaN : Number.parseFloat(raw);
    if (Number.isFinite(v)) f[k satisfies NumberKey] = v;
  }
  return f;
}

/**
 * Serialises a filter into URL params (empty values omitted, stable key order).
 * @param f Filter.
 * @returns Search params.
 */
export function filterToParams(f: CatalogFilter): URLSearchParams {
  const p = new URLSearchParams();
  if (f.q?.trim()) p.set("q", f.q.trim());
  if (f.sortBy) p.set("sort", f.sortBy);
  if (f.sortType) p.set("dir", f.sortType);
  for (const k of ARRAY_KEYS) {
    const v = f[k];
    if (v && v.length) p.set(k, v.join(","));
  }
  for (const k of NUMBER_KEYS) {
    const v = f[k];
    if (v !== undefined && Number.isFinite(v)) p.set(k, String(v));
  }
  return p;
}

/**
 * Cycles a genre through include → exclude → none (tri-state chip).
 * @param f Current filter.
 * @param id Genre id.
 * @param key Which dictionary (`genres` or `tags`).
 * @returns New filter.
 */
export function cycleTriState(f: CatalogFilter, id: number, key: "genres" | "tags"): CatalogFilter {
  const incKey = key;
  const excKey = key === "genres" ? "genresExclude" : "tagsExclude";
  const inc = f[incKey] ?? [];
  const exc = f[excKey] ?? [];
  if (inc.includes(id)) return { ...f, [incKey]: inc.filter((x) => x !== id), [excKey]: [...exc, id] };
  if (exc.includes(id)) return { ...f, [excKey]: exc.filter((x) => x !== id) };
  return { ...f, [incKey]: [...inc, id] };
}

/**
 * Toggles an id in an array filter.
 * @param f Filter.
 * @param key Array key.
 * @param id Id to toggle.
 */
export function toggleId(f: CatalogFilter, key: ArrayKey, id: number): CatalogFilter {
  const cur = f[key] ?? [];
  return { ...f, [key]: cur.includes(id) ? cur.filter((x) => x !== id) : [...cur, id] };
}

/**
 * Number of active filter criteria (for the badge on the filter button).
 * @param f Filter.
 */
export function activeFilterCount(f: CatalogFilter): number {
  let n = 0;
  for (const k of ARRAY_KEYS) n += f[k]?.length ?? 0;
  for (const k of NUMBER_KEYS) if (f[k] !== undefined) n += 1;
  return n;
}
