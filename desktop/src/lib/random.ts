/**
 * "Мне повезёт": picks a random well-rated title from the catalog.
 * @module random
 */
import { ipc } from "./ipc";
import type { AnimeSummary, CatalogFilter } from "./types";

/** Pages of the "good titles" pool to pick from (60 titles per page). */
const POOL_PAGES = 15;

/**
 * Picks a random title.
 * @param extra Extra filter (genres etc.).
 * @param rnd Random source (tests).
 * @param catalog Catalog implementation (tests).
 * @returns A title or `null` when the catalog returned nothing.
 */
export async function randomTitle(
  extra: Partial<CatalogFilter> = {},
  rnd: () => number = Math.random,
  catalog: (f: CatalogFilter) => Promise<{ items: AnimeSummary[] }> = ipc.catalog,
): Promise<AnimeSummary | null> {
  const base: CatalogFilter = { sortBy: "rating_score", sortType: "desc", votesMin: 100, ...extra };
  const page = 1 + Math.floor(rnd() * POOL_PAGES);
  let items = (await catalog({ ...base, page })).items;
  if (!items.length && page !== 1) items = (await catalog({ ...base, page: 1 })).items;
  if (!items.length) return null;
  return items[Math.floor(rnd() * items.length)] ?? null;
}
