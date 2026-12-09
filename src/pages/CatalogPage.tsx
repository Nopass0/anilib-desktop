/**
 * Catalog: responsive poster grid with infinite scroll and a glass filter panel
 * (genres tri-state include/exclude, formats, status, year, rating, sort). Filters live in the URL.
 * @module pages/CatalogPage
 */
import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { ArrowDownWideNarrow, ArrowUpNarrowWide, CloudOff, RotateCcw, SearchX } from "lucide-react";
import { useMemo, useState, type ReactNode } from "react";
import { useSearchParams } from "react-router-dom";
import { AnimeCard } from "../components/AnimeCard";
import { CardSkeletons, EmptyState, Sentinel } from "../components/ui";
import { Slider } from "../components/Slider";
import { activeFilterCount, cycleTriState, filterFromParams, filterToParams, SORT_OPTIONS, toggleId } from "../lib/catalogParams";
import { ipc } from "../lib/ipc";
import type { CatalogFilter, SortBy } from "../lib/types";

/**
 * Catalog page.
 */
export default function CatalogPage(): ReactNode {
  const [params, setParams] = useSearchParams();
  const filter = useMemo(() => filterFromParams(params), [params]);
  const [genreQuery, setGenreQuery] = useState("");
  const constants = useQuery({ queryKey: ["constants"], queryFn: ipc.constants, staleTime: Infinity });

  /** Writes a new filter into the URL. */
  const setFilter = (f: CatalogFilter): void => setParams(filterToParams(f), { replace: true });

  const results = useInfiniteQuery({
    queryKey: ["catalog", filterToParams(filter).toString()],
    queryFn: ({ pageParam }) => ipc.catalog({ ...filter, page: pageParam.page, ...(pageParam.seed ? { seed: pageParam.seed } : {}) }),
    initialPageParam: { page: 1, seed: null as string | null },
    getNextPageParam: (last) => (last.hasNext ? { page: last.page + 1, seed: last.seed } : undefined),
  });
  const items = (results.data?.pages ?? []).flatMap((p) => p.items);
  const genres = (constants.data?.genres ?? []).filter((g) => g.label.toLowerCase().includes(genreQuery.toLowerCase()));
  const year = new Date().getFullYear();

  return (
    <div className="catalog">
      <div>
        <div className="toolbar">
          <h1 className="h1" style={{ margin: 0 }}>
            Каталог
          </h1>
          {filter.q ? <span className="chip on">«{filter.q}»</span> : null}
          <span className="spacer" />
          <select className="select" aria-label="Сортировка" value={filter.sortBy ?? "rating_score"} onChange={(e) => setFilter({ ...filter, sortBy: e.target.value as SortBy })}>
            {SORT_OPTIONS.map((o) => (
              <option key={o.value} value={o.value}>
                {o.label}
              </option>
            ))}
          </select>
          <button
            className="btn icon-btn"
            aria-label={filter.sortType === "asc" ? "По возрастанию" : "По убыванию"}
            title={filter.sortType === "asc" ? "По возрастанию" : "По убыванию"}
            onClick={() => setFilter({ ...filter, sortType: filter.sortType === "asc" ? "desc" : "asc" })}
          >
            {filter.sortType === "asc" ? <ArrowUpNarrowWide size={16} /> : <ArrowDownWideNarrow size={16} />}
          </button>
        </div>

        {results.isPending && <CardSkeletons count={18} />}
        {results.isError && (
          <EmptyState icon={CloudOff} title="Каталог не загрузился">
            <div className="dim">{results.error.message}</div>
            <button className="btn" onClick={() => void results.refetch()}>
              Повторить
            </button>
          </EmptyState>
        )}
        {results.isSuccess && items.length === 0 && <EmptyState icon={SearchX} title="Ничего не найдено — попробуйте ослабить фильтры" />}
        <div className="grid">
          {items.map((t, i) => (
            <AnimeCard key={`${t.id}-${i}`} anime={t} index={i % 60} />
          ))}
        </div>
        <Sentinel disabled={!results.hasNextPage || results.isFetchingNextPage} onVisible={() => void results.fetchNextPage()} />
        {results.isFetchingNextPage && <CardSkeletons count={6} />}
      </div>

      <aside className="filters glass" aria-label="Фильтры">
        <div className="row">
          <strong>Фильтры</strong>
          {activeFilterCount(filter) > 0 && <span className="badge accent">{activeFilterCount(filter)}</span>}
          <span className="spacer" />
          <button className="btn ghost sm" onClick={() => setFilter({ ...(filter.q ? { q: filter.q } : {}), ...(filter.sortBy ? { sortBy: filter.sortBy } : {}) })}>
            <RotateCcw size={13} /> Сброс
          </button>
        </div>

        <h4>Формат</h4>
        <div className="chips">
          {(constants.data?.types ?? []).map((t) => (
            <button key={t.id} className={`chip ${filter.types?.includes(t.id) ? "on" : ""}`} onClick={() => setFilter(toggleId(filter, "types", t.id))}>
              {t.label}
            </button>
          ))}
        </div>

        <h4>Статус</h4>
        <div className="chips">
          {(constants.data?.status ?? []).map((t) => (
            <button key={t.id} className={`chip ${filter.status?.includes(t.id) ? "on" : ""}`} onClick={() => setFilter(toggleId(filter, "status", t.id))}>
              {t.label}
            </button>
          ))}
        </div>

        <h4>Год выхода</h4>
        <div className="row">
          <input className="input" type="number" min={1950} max={year + 1} placeholder="от" aria-label="Год от" style={{ width: "50%" }} value={filter.yearMin ?? ""} onChange={(e) => setFilter(withNumber(filter, "yearMin", e.target.value))} />
          <input className="input" type="number" min={1950} max={year + 1} placeholder="до" aria-label="Год до" style={{ width: "50%" }} value={filter.yearMax ?? ""} onChange={(e) => setFilter(withNumber(filter, "yearMax", e.target.value))} />
        </div>

        <h4>Рейтинг от {filter.ratingMin ?? 0}</h4>
        <Slider bare label="Минимальный рейтинг" min={0} max={10} step={0.5} value={filter.ratingMin ?? 0} onChange={(v) => setFilter(withNumber(filter, "ratingMin", v === 0 ? "" : String(v)))} />

        <h4>Жанры · клик — включить, ещё клик — исключить</h4>
        <input className="input" placeholder="Найти жанр" aria-label="Найти жанр" value={genreQuery} onChange={(e) => setGenreQuery(e.target.value)} style={{ width: "100%", marginBottom: 8 }} />
        <div className="chips">
          {genres.map((g) => {
            const state = filter.genres?.includes(g.id) ? "on" : filter.genresExclude?.includes(g.id) ? "off" : "";
            return (
              <button key={g.id} className={`chip ${state}`} aria-pressed={state === "on" ? true : state === "off" ? "mixed" : false} onClick={() => setFilter(cycleTriState(filter, g.id, "genres"))}>
                {g.label}
              </button>
            );
          })}
        </div>
      </aside>
    </div>
  );
}

/**
 * Returns a filter with a numeric field set or removed (empty string).
 * @param f Filter.
 * @param key Field.
 * @param raw Input value.
 */
function withNumber(f: CatalogFilter, key: "yearMin" | "yearMax" | "ratingMin", raw: string): CatalogFilter {
  const next = { ...f };
  const v = Number.parseFloat(raw);
  if (raw === "" || !Number.isFinite(v)) delete next[key];
  else next[key] = v;
  return next;
}
