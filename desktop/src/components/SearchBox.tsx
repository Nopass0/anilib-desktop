/**
 * Title-bar search with live results (debounced), keyboard navigation and `Ctrl+K` focus.
 * Enter opens the highlighted title, or the catalog with the query when nothing is highlighted.
 * @module components/SearchBox
 */
import { useQuery } from "@tanstack/react-query";
import { Loader2, Search } from "lucide-react";
import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { useNavigate } from "react-router-dom";
import { altName, titleName } from "../lib/format";
import { ipc } from "../lib/ipc";
import type { AnimeSummary } from "../lib/types";
import { Img } from "./Img";

/**
 * Debounces a value.
 * @param value Source value.
 * @param ms Delay.
 * @returns Value updated `ms` after the last change.
 */
export function useDebounced<T>(value: T, ms: number): T {
  const [v, setV] = useState(value);
  useEffect(() => {
    const t = window.setTimeout(() => setV(value), ms);
    return () => window.clearTimeout(t);
  }, [value, ms]);
  return v;
}

/** Props (search function injectable for tests). */
export interface SearchBoxProps {
  /** Search implementation (default: catalog API). */
  search?: (q: string) => Promise<AnimeSummary[]>;
  /** Debounce delay in ms. */
  delay?: number;
}

/** Default search: first catalog page sorted by popularity. */
const defaultSearch = async (q: string): Promise<AnimeSummary[]> => (await ipc.catalog({ q, sortBy: "rating_score" })).items.slice(0, 8);

/**
 * Search field component.
 * @param props Component props.
 */
export function SearchBox({ search = defaultSearch, delay = 280 }: SearchBoxProps): ReactNode {
  const [q, setQ] = useState("");
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(-1);
  const input = useRef<HTMLInputElement | null>(null);
  const nav = useNavigate();
  const dq = useDebounced(q.trim(), delay);

  const { data = [], isFetching } = useQuery({
    queryKey: ["search", dq],
    queryFn: () => search(dq),
    enabled: dq.length >= 2,
    staleTime: 60_000,
  });

  useEffect(() => {
    const onKey = (e: globalThis.KeyboardEvent): void => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        input.current?.focus();
        input.current?.select();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  useEffect(() => setActive(-1), [dq]);

  /** Opens a result and resets the field. */
  const openTitle = (t: AnimeSummary): void => {
    setOpen(false);
    setQ("");
    input.current?.blur();
    nav(`/title/${t.slug_url}`);
  };

  /** Keyboard handling: arrows move the highlight, Enter opens, Escape closes. */
  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>): void => {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      setActive((a) => Math.min(data.length - 1, a + 1));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setActive((a) => Math.max(-1, a - 1));
    } else if (e.key === "Enter") {
      const t = data[active];
      if (t) openTitle(t);
      else if (q.trim()) {
        setOpen(false);
        nav(`/catalog?q=${encodeURIComponent(q.trim())}`);
      }
    } else if (e.key === "Escape") {
      setOpen(false);
      input.current?.blur();
    }
  };

  const showList = open && dq.length >= 2;
  return (
    <div className="search">
      <label className="search-box">
        {isFetching ? <Loader2 size={16} className="spin dim" /> : <Search size={16} className="dim" />}
        <input
          ref={input}
          value={q}
          placeholder="Поиск аниме…"
          aria-label="Поиск"
          role="combobox"
          aria-expanded={showList}
          aria-controls="search-results"
          onChange={(e) => {
            setQ(e.target.value);
            setOpen(true);
          }}
          onFocus={() => setOpen(true)}
          onBlur={() => window.setTimeout(() => setOpen(false), 150)}
          onKeyDown={onKeyDown}
        />
        <span className="kbd">Ctrl K</span>
      </label>
      {showList && (
        <div id="search-results" className="search-results glass-strong" role="listbox">
          {data.length === 0 && !isFetching && <div className="dim" style={{ padding: 10 }}>Ничего не найдено</div>}
          {data.map((t, i) => (
            <div
              key={t.id}
              role="option"
              aria-selected={i === active}
              className="search-item"
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => openTitle(t)}
              onMouseEnter={() => setActive(i)}
            >
              <Img src={t.cover?.thumbnail || t.cover?.default} className="search-thumb" />
              <div style={{ minWidth: 0 }}>
                <div style={{ fontWeight: 600 }}>{titleName(t)}</div>
                <div className="dim" style={{ fontSize: 12 }}>
                  {[t.type?.label, t.releaseDateString?.slice(-7), altName(t)].filter(Boolean).join(" · ")}
                </div>
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
