/**
 * Home: "continue watching" row and the new-episodes feed grouped by day, with infinite scroll and
 * a voice-over/subtitles filter.
 * @module pages/HomePage
 */
import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { Clapperboard, CloudOff, Flame, History, Mic, Play, Sparkles, Star, Subtitles, Zap } from "lucide-react";
import { useMemo, useState, type ReactNode } from "react";
import { useNavigate } from "react-router-dom";
import { AnimeCard } from "../components/AnimeCard";
import { EmptyState, FeedSkeletons, Segmented, Sentinel } from "../components/ui";
import { compareEpisodeNumbers, groupByDay, timeAgo, titleName } from "../lib/format";
import { ipc } from "../lib/ipc";
import { useContextMenu } from "../state/contextMenu";
import type { AnimeSummary, Episode, WatchEntry } from "../lib/types";
import { Img } from "../components/Img";
import { HeroCarousel, NewEpisodeCard, Row } from "../components/HomeBlocks";
import { ClipGrid } from "../components/ClipViews";

/** Feed filter. */
type FeedFilter = "all" | "voice" | "subs";

/**
 * Unique new episodes of a feed item (optionally filtered by translation type).
 * @param t Feed item.
 * @param filter Filter.
 * @returns Episodes sorted by number.
 */
export function feedEpisodes(t: AnimeSummary, filter: FeedFilter): Episode[] {
  const items = t.metadata?.latest_items?.items ?? [];
  const want = filter === "voice" ? 2 : filter === "subs" ? 1 : null;
  const seen = new Map<string, Episode>();
  for (const ep of items) {
    if (want !== null && !(ep.players ?? []).some((p) => p.translation_type?.id === want)) continue;
    if (!seen.has(ep.number)) seen.set(ep.number, ep);
  }
  return [...seen.values()].sort((a, b) => compareEpisodeNumbers(a.number, b.number));
}

/**
 * Unique team names across a feed item's new episodes.
 * @param t Feed item.
 */
export function feedTeams(t: AnimeSummary): string[] {
  const names = new Set<string>();
  for (const ep of t.metadata?.latest_items?.items ?? []) for (const p of ep.players ?? []) if (p.team?.name) names.add(p.team.name);
  return [...names];
}

/**
 * "Continue watching" row.
 * @param props.entries History entries.
 */
function ContinueRow({ entries }: { entries: WatchEntry[] }): ReactNode {
  const nav = useNavigate();
  if (!entries.length) return null;
  return (
    <section className="section" style={{ marginTop: 6 }}>
      <div className="section-head">
        <span className="section-icon"><History size={17} /></span>
        <h2 className="h2">Продолжить просмотр</h2>
      </div>
      <div className="scroller">
        {entries.map((e, i) => (
          <AnimeCard
            key={e.animeId}
            index={i}
            anime={{ id: e.animeId, name: e.title, rus_name: e.title, eng_name: null, slug_url: e.slugUrl, model: "anime", cover: e.cover ? { default: e.cover, md: e.cover, thumbnail: e.cover } : null, ageRestriction: null, type: null, rating: null, status: null, releaseDateString: null, shiki_rate: null, last_item_at: null, metadata: null }}
            meta={`Серия ${e.episodeNumber}`}
            progress={e.duration ? e.position / e.duration : 0}
            onClick={() => nav(`/watch/${e.slugUrl}/${e.episodeId}?t=${Math.floor(e.position)}`)}
          />
        ))}
      </div>
    </section>
  );
}

/**
 * Feed entry.
 * @param props.item Title with new episodes.
 * @param props.filter Translation filter.
 * @param props.index Animation index.
 */
function FeedItem({ item, filter, index }: { item: AnimeSummary; filter: FeedFilter; index: number }): ReactNode {
  const nav = useNavigate();
  const eps = feedEpisodes(item, filter);
  const teams = feedTeams(item);
  const ctx = useContextMenu();
  if (!eps.length) return null;
  const last = eps[eps.length - 1];
  return (
    <article className="feed-item glass" style={{ animationDelay: `${Math.min(index, 20) * 25}ms` }} onClick={() => nav(`/title/${item.slug_url}`)}
      onContextMenu={ctx.handler(() => [
        ...(last ? [{ label: `Смотреть серию ${last.number}`, icon: "play" as const, run: () => void nav(`/watch/${item.slug_url}/${last.id}`) }] : []),
        { label: "Открыть тайтл", icon: "open", run: () => void nav(`/title/${item.slug_url}`) },
        "sep",
        { label: "Копировать название", icon: "copy", run: () => ctx.copy(titleName(item)) },
      ], titleName(item))}>
      <Img src={item.cover?.thumbnail || item.cover?.md || item.cover?.default} className="feed-cover" priority="low" />
      <div style={{ minWidth: 0 }}>
        <div className="row" style={{ gap: 8 }}>
          <div style={{ fontWeight: 650, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>{titleName(item)}</div>
          <span className="spacer" />
          <span className="dim" style={{ fontSize: 12, whiteSpace: "nowrap" }}>
            {timeAgo(item.last_item_at)}
          </span>
        </div>
        <div className="dim" style={{ fontSize: 12 }}>
          {[item.type?.label, item.status?.label].filter(Boolean).join(" · ")}
        </div>
        <div className="feed-eps">
          {eps.slice(-6).map((ep) => (
            <button
              key={ep.id}
              className="ep-pill"
              onClick={(e) => {
                e.stopPropagation();
                nav(`/watch/${item.slug_url}/${ep.id}`);
              }}
            >
              <Play size={11} fill="currentColor" /> {ep.number} серия
            </button>
          ))}
        </div>
        {teams.length > 0 && <div className="teams-line">{teams.join(" · ")}</div>}
      </div>
    </article>
  );
}

/**
 * Home page.
 */
export default function HomePage(): ReactNode {
  const [filter, setFilter] = useState<FeedFilter>("all");
  const history = useQuery({ queryKey: ["history", "recent"], queryFn: () => ipc.historyRecent(20) });
  const feed = useInfiniteQuery({
    queryKey: ["latest"],
    queryFn: ({ pageParam }) => ipc.latest(pageParam),
    initialPageParam: 1,
    getNextPageParam: (last) => (last.hasNext && last.items.length ? last.page + 1 : undefined),
  });
  const items = useMemo(() => {
    const seen = new Set<number>();
    return (feed.data?.pages ?? []).flatMap((p) => p.items).filter((t) => (seen.has(t.id) ? false : (seen.add(t.id), true)));
  }, [feed.data]);
  const groups = useMemo(() => groupByDay(items, (t) => t.last_item_at), [items]);
  const fresh = useMemo(
    () =>
      items
        .slice(0, 16)
        .map((item) => ({ item, ep: feedEpisodes(item, "all").at(-1) }))
        .filter((x): x is { item: AnimeSummary; ep: Episode } => !!x.ep),
    [items],
  );
  const ongoing = useQuery({ queryKey: ["catalog-row", "ongoing"], queryFn: () => ipc.catalog({ status: [1], sortBy: "rating_score", sortType: "desc" }), enabled: !!feed.data, staleTime: 30 * 60_000 });
  const top = useQuery({ queryKey: ["catalog-row", "top"], queryFn: () => ipc.catalog({ sortBy: "rate_avg", sortType: "desc", votesMin: 2000 }), enabled: !!feed.data, staleTime: 60 * 60_000 });
  const clips = useQuery({ queryKey: ["clips", "home"], queryFn: () => ipc.clipsList(null) });

  return (
    <div>
      {feed.isPending ? <div className="skeleton" style={{ height: 380, borderRadius: 20 }} /> : <HeroCarousel items={items.slice(0, 7)} latestOf={(t) => feedEpisodes(t, "all").at(-1)} />}
      <ContinueRow entries={history.data ?? []} />
      {fresh.length > 0 && (
        <Row title="Только что вышли" icon={<Zap size={17} />}>
          {fresh.map(({ item, ep }, i) => (
            <NewEpisodeCard key={item.id} item={item} ep={ep} teams={feedTeams(item)} index={i} />
          ))}
        </Row>
      )}
      {(ongoing.data?.items.length ?? 0) > 0 && (
        <Row title="Популярные онгоинги" icon={<Flame size={17} />}>
          {ongoing.data?.items.slice(0, 24).map((t, i) => <AnimeCard key={t.id} anime={t} index={i} />)}
        </Row>
      )}
      {(top.data?.items.length ?? 0) > 0 && (
        <Row title="Лучшие по рейтингу" icon={<Star size={17} />}>
          {top.data?.items.slice(0, 24).map((t, i) => <AnimeCard key={t.id} anime={t} index={i} />)}
        </Row>
      )}
      {(clips.data?.length ?? 0) > 0 && (
        <section className="section">
          <div className="section-head">
            <span className="section-icon">
              <Clapperboard size={17} />
            </span>
            <h2 className="h2">Мои клипы</h2>
          </div>
          <ClipGrid clips={(clips.data ?? []).slice(0, 6)} />
        </section>
      )}
      <div className="section-head section">
        <span className="section-icon"><Sparkles size={17} /></span>
        <h1 className="h1" style={{ margin: 0 }}>
          Вся лента
        </h1>
        <span className="spacer" />
        <Segmented<FeedFilter>
          label="Тип перевода"
          value={filter}
          onChange={setFilter}
          options={[
            { value: "all", label: "Все" },
            { value: "voice", label: <span className="row" style={{ gap: 6 }}><Mic size={13} /> Озвучка</span> },
            { value: "subs", label: <span className="row" style={{ gap: 6 }}><Subtitles size={13} /> Субтитры</span> },
          ]}
        />
      </div>

      {feed.isError && (
        <EmptyState icon={CloudOff} title="Не удалось загрузить ленту">
          <div className="dim">{feed.error.message}</div>
          <button className="btn" onClick={() => void feed.refetch()}>
            Повторить
          </button>
        </EmptyState>
      )}
      {feed.isPending && <FeedSkeletons />}
      {groups.map(([day, list]) => (
        <section key={day}>
          <div className="feed-day">{day}</div>
          <div className="feed-list">
            {list.map((t, i) => (
              <FeedItem key={t.id} item={t} filter={filter} index={i} />
            ))}
          </div>
        </section>
      ))}
      <Sentinel disabled={!feed.hasNextPage || feed.isFetchingNextPage} onVisible={() => void feed.fetchNextPage()} />
      {feed.isFetchingNextPage && <div style={{ marginTop: 14 }}><FeedSkeletons count={4} /></div>}
    </div>
  );
}
