/**
 * Poster card with hover lift/glow, rating, type and status badges and optional progress bar.
 * @module components/AnimeCard
 */
import { useQueryClient } from "@tanstack/react-query";
import { Play, Star } from "lucide-react";
import { useEffect, useRef, type CSSProperties, type MouseEvent, type ReactNode } from "react";
import { useNavigate } from "react-router-dom";
import { scoreOf, titleName } from "../lib/format";
import { ipc } from "../lib/ipc";
import type { AnimeSummary } from "../lib/types";
import { ParallaxCover } from "./ParallaxCover";
import { useContextMenu } from "../state/contextMenu";
import { openUrl } from "@tauri-apps/plugin-opener";

/**
 * Mouse handler: tilts the poster in 3D towards the cursor and moves the light sheen.
 * Writes CSS variables directly (no React re-render per mouse move).
 * @param e Mouse event on the cover.
 */
export function tilt(e: MouseEvent<HTMLElement>): void {
  const el = e.currentTarget;
  const r = el.getBoundingClientRect();
  const x = (e.clientX - r.left) / r.width;
  const y = (e.clientY - r.top) / r.height;
  el.style.setProperty("--ry", `${(x - 0.5) * 12}deg`);
  el.style.setProperty("--rx", `${(0.5 - y) * 10}deg`);
  el.style.setProperty("--mx", `${x * 100}%`);
  el.style.setProperty("--my", `${y * 100}%`);
}

/**
 * Mouse-leave handler: smoothly returns the poster to rest.
 * @param e Mouse event.
 */
export function untilt(e: MouseEvent<HTMLElement>): void {
  e.currentTarget.style.setProperty("--ry", "0deg");
  e.currentTarget.style.setProperty("--rx", "0deg");
}

/** Props. */
export interface AnimeCardProps {
  anime: AnimeSummary;
  /** Extra line under the title (defaults to type · year). */
  meta?: ReactNode;
  /** Bottom badges on the poster. */
  badges?: ReactNode;
  /** 0..1 watch progress bar. */
  progress?: number;
  /** Index for staggered entrance animation. */
  index?: number;
  /** Custom click (defaults to opening the title page). */
  onClick?: () => void;
}

/**
 * Card component.
 * @param props Component props.
 */
export function AnimeCard({ anime, meta, badges, progress, index = 0, onClick }: AnimeCardProps): ReactNode {
  const nav = useNavigate();
  const qc = useQueryClient();
  const prefetchTimer = useRef(0);
  useEffect(() => () => window.clearTimeout(prefetchTimer.current), []);
  const cancelPrefetch = (): void => {
    window.clearTimeout(prefetchTimer.current);
  };
  const schedulePrefetch = (): void => {
    window.clearTimeout(prefetchTimer.current);
    prefetchTimer.current = window.setTimeout(() => {
      void qc.prefetchQuery({ queryKey: ["title", anime.slug_url], queryFn: () => ipc.title(anime.slug_url), staleTime: 5 * 60_000 });
      void qc.prefetchQuery({ queryKey: ["episodes", anime.id], queryFn: () => ipc.episodes(anime.id), staleTime: 5 * 60_000 });
    }, 120);
  };
  const score = scoreOf(anime);
  const year = anime.releaseDateString?.match(/\d{4}/)?.[0];
  const style: CSSProperties = { animationDelay: `${Math.min(index, 24) * 22}ms` };
  const open = (): void => {
    cancelPrefetch();
    if (onClick) onClick();
    else void nav(`/title/${anime.slug_url}`);
  };
  const ctx = useContextMenu();
  const siteUrl = `https://v5.animelib.org/ru/anime/${anime.slug_url}`;
  return (
    <article
      className="card"
      style={style}
      onClick={open}
      onMouseEnter={schedulePrefetch}
      onMouseLeave={cancelPrefetch}
      onContextMenu={ctx.handler(() => [
        { label: "Открыть", icon: "open", run: open },
        { label: "Страница тайтла", icon: "open", run: () => void nav(`/title/${anime.slug_url}`) },
        "sep",
        { label: "Копировать название", icon: "copy", run: () => ctx.copy(titleName(anime)) },
        { label: "Копировать ссылку", icon: "link", run: () => ctx.copy(siteUrl) },
        { label: "Открыть на сайте", icon: "external", run: () => void openUrl(siteUrl) },
      ], titleName(anime))} onKeyDown={(e) => e.key === "Enter" && open()} tabIndex={0} aria-label={titleName(anime)}>
      <div className="card-cover" onMouseMove={tilt} onMouseLeave={untilt}>
        <ParallaxCover src={anime.cover?.md || anime.cover?.thumbnail || anime.cover?.default} className="fill" interactive="parent" />
        <span className="card-sheen" aria-hidden />
        <div className="card-badges">
          {score > 0 ? (
            <span className="badge">
              <Star size={11} fill="currentColor" /> {score.toFixed(1)}
            </span>
          ) : (
            <span />
          )}
          {anime.status?.id === 1 ? <span className="badge accent">Онгоинг</span> : null}
        </div>
        <div className="card-play" aria-hidden>
          <span>
            <Play size={22} fill="#fff" color="#fff" />
          </span>
        </div>
        {badges ? <div className="card-bottom">{badges}</div> : null}
        {progress !== undefined ? (
          <div className="card-progress">
            <i style={{ width: `${Math.round(Math.min(1, Math.max(0, progress)) * 100)}%` }} />
          </div>
        ) : null}
      </div>
      <div className="card-title">{titleName(anime)}</div>
      <div className="card-meta">{meta ?? [anime.type?.label, year].filter(Boolean).join(" · ")}</div>
    </article>
  );
}
