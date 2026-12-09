/**
 * Home page building blocks: hero carousel with descriptions, wide "new episode" cards and
 * horizontally scrolling rows with arrows.
 * @module components/HomeBlocks
 */
import { useQuery } from "@tanstack/react-query";
import { ChevronLeft, ChevronRight, Info, Play, Star } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { useNavigate } from "react-router-dom";
import { scoreOf, timeAgo, titleName } from "../lib/format";
import { imgSrc } from "../lib/img";
import { ipc } from "../lib/ipc";
import type { AnimeSummary, Episode } from "../lib/types";
import { ParallaxCover } from "./ParallaxCover";
import { Skeleton } from "./ui";

/**
 * Index of the next slide (wraps around).
 * @param i Current index.
 * @param n Slide count.
 * @param dir Direction.
 */
export function nextSlide(i: number, n: number, dir: 1 | -1): number {
  if (n <= 0) return 0;
  return (i + dir + n) % n;
}

/**
 * Hero carousel: big banner per title with background art, cover, rating, genres, description and
 * actions. Auto-advances every 9 s (pauses on hover).
 * @param props.items Titles (with `metadata.latest_items` for the "watch episode" action).
 * @param props.latestOf Latest episode resolver.
 */
export function HeroCarousel({ items, latestOf }: { items: readonly AnimeSummary[]; latestOf: (t: AnimeSummary) => Episode | undefined }): ReactNode {
  const nav = useNavigate();
  const [i, setI] = useState(0);
  const [hover, setHover] = useState(false);
  const cur = items[i];
  const details = useQuery({ queryKey: ["title", cur?.slug_url], queryFn: () => ipc.title(cur?.slug_url ?? ""), enabled: !!cur, staleTime: 10 * 60_000 });
  useEffect(() => {
    if (hover || items.length < 2) return;
    const t = window.setTimeout(() => setI((x) => nextSlide(x, items.length, 1)), 9000);
    return () => window.clearTimeout(t);
  }, [i, hover, items.length]);
  if (!cur) return <Skeleton h={360} radius={20} />;
  const d = details.data;
  const ep = latestOf(cur);
  const score = scoreOf(cur);
  return (
    <section className="hero-carousel" onMouseEnter={() => setHover(true)} onMouseLeave={() => setHover(false)}>
      {items.map((t, k) =>
        k === i ? (
          <div key={t.id} className="hc-bg on" style={{ backgroundImage: `url("${imgSrc(d?.background?.url ? d.background.url : t.cover?.default)}")` }} />
        ) : null,
      )}
      <div className="hc-shade" />
      <div className="hc-body" key={cur.id}>
        <ParallaxCover src={cur.cover?.default} alt={titleName(cur)} className="hc-cover" eager />
        <div className="hc-info">
          <div className="row wrap" style={{ gap: 6 }}>
            <span className="badge accent">Новинка</span>
            {cur.type && <span className="badge">{cur.type.label}</span>}
            {score > 0 && (
              <span className="badge">
                <Star size={11} fill="currentColor" /> {score.toFixed(1)}
              </span>
            )}
            {cur.last_item_at && <span className="badge">{timeAgo(cur.last_item_at)}</span>}
          </div>
          <h2 className="hc-title">{titleName(cur)}</h2>
          {d?.genres?.length ? <div className="hc-genres">{d.genres.slice(0, 5).map((g) => g.name).join(" · ")}</div> : null}
          <p className="hc-desc">{d?.description || " "}</p>
          <div className="row wrap">
            {ep && (
              <button className="btn primary" onClick={() => nav(`/watch/${cur.slug_url}/${ep.id}`)}>
                <Play size={15} fill="currentColor" /> Серия {ep.number}
              </button>
            )}
            <button className="btn" onClick={() => nav(`/title/${cur.slug_url}`)}>
              <Info size={15} /> Подробнее
            </button>
          </div>
        </div>
      </div>
      {items.length > 1 && (
        <>
          <button className="hc-arrow left" aria-label="Предыдущий" onClick={() => setI((x) => nextSlide(x, items.length, -1))}>
            <ChevronLeft size={20} />
          </button>
          <button className="hc-arrow right" aria-label="Следующий" onClick={() => setI((x) => nextSlide(x, items.length, 1))}>
            <ChevronRight size={20} />
          </button>
          <div className="hc-dots">
            {items.map((t, k) => (
              <button key={t.id} className={k === i ? "on" : ""} aria-label={`Слайд ${k + 1}`} onClick={() => setI(k)}>
                {k === i && !hover ? <i /> : null}
              </button>
            ))}
          </div>
        </>
      )}
    </section>
  );
}

/**
 * Row with a header and a horizontally scrolling body with arrow buttons.
 * @param props.title Heading.
 * @param props.icon Optional icon.
 * @param props.action Optional header action.
 * @param props.children Items.
 */
export function Row({ title, icon, action, children }: { title: string; icon?: ReactNode; action?: ReactNode; children: ReactNode }): ReactNode {
  const ref = useRef<HTMLDivElement | null>(null);
  /** Scrolls by most of the visible width. */
  const scroll = (dir: 1 | -1): void => ref.current?.scrollBy({ left: dir * ref.current.clientWidth * 0.85, behavior: "smooth" });
  return (
    <section className="section home-row">
      <div className="section-head">
        {icon ? <span className="section-icon">{icon}</span> : null}
        <h2 className="h2">{title}</h2>
        <span className="spacer" />
        {action}
        <button className="nav-btn" aria-label="Назад" onClick={() => scroll(-1)}>
          <ChevronLeft size={16} />
        </button>
        <button className="nav-btn" aria-label="Вперёд" onClick={() => scroll(1)}>
          <ChevronRight size={16} />
        </button>
      </div>
      <div className="scroller" ref={ref}>
        {children}
      </div>
    </section>
  );
}

/**
 * Wide card of a freshly released episode: art, cover, title, episode, teams.
 * @param props.item Title.
 * @param props.ep Latest episode.
 * @param props.teams Team names.
 * @param props.index Animation index.
 */
export function NewEpisodeCard({ item, ep, teams, index }: { item: AnimeSummary; ep: Episode; teams: string[]; index: number }): ReactNode {
  const nav = useNavigate();
  return (
    <button className="ne-card" style={{ animationDelay: `${Math.min(index, 12) * 40}ms` }} onClick={() => nav(`/watch/${item.slug_url}/${ep.id}`)}>
      <span className="ne-bg" style={{ backgroundImage: `url("${imgSrc(item.cover?.thumbnail || item.cover?.md || item.cover?.default)}")` }} />
      <ParallaxCover src={item.cover?.md || item.cover?.thumbnail || item.cover?.default} className="ne-cover" interactive="parent" />
      <span className="ne-info">
        <span className="ne-ep">
          <Play size={11} fill="currentColor" /> Серия {ep.number}
        </span>
        <b className="ne-title">{titleName(item)}</b>
        <span className="ne-meta">{[item.type?.label, timeAgo(item.last_item_at)].filter(Boolean).join(" · ")}</span>
        {teams.length > 0 && <span className="ne-teams">{teams.slice(0, 3).join(" · ")}</span>}
      </span>
    </button>
  );
}
