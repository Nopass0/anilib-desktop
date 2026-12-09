/**
 * Title page: blurred hero, description, list (bookmark) menu, episodes with progress/download
 * marks, batch download dialog and related/similar titles.
 * @module pages/TitlePage
 */
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { BookmarkCheck, BookmarkPlus, CalendarClock, Check, ChevronDown, CloudOff, Download, Heart, Loader2, Pause, Play, RotateCcw, Star, Trash2, X, type LucideIcon } from "lucide-react";
import { useEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { useNavigate, useParams } from "react-router-dom";
import { AnimeCard } from "../components/AnimeCard";
import { EmptyState, Menu, MenuItem, Modal, Segmented, Skeleton } from "../components/ui";
import { altName, formatBytes, plural, scoreOf, titleName } from "../lib/format";
import { ipc, toAppError } from "../lib/ipc";
import { sortEpisodes } from "../lib/player";
import { resolveDirect } from "../lib/source";
import type { AnimeDetails, Episode } from "../lib/types";
import { useAuth } from "../state/auth";
import { downloadedEpisodes, useDownloads } from "../state/downloads";
import { Comments } from "../components/Comments";
import { ClipGrid } from "../components/ClipViews";
import { useEpisodeThumbs } from "../lib/thumbs";
import { useContextMenu } from "../state/contextMenu";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useSettings } from "../state/settings";
import { useToast } from "../state/toast";
import { ParallaxCover } from "../components/ParallaxCover";
import { imgSrc } from "../lib/img";

/**
 * Picks a Lucide icon for a bookmark folder by its name.
 */
function folderIcon(name: string): LucideIcon {
  const n = name.toLowerCase();
  if (n.includes("смотрю") || n.includes("watching")) return Play;
  if (n.includes("заплан") || n.includes("planned")) return CalendarClock;
  if (n.includes("просмотр") || n.includes("finished") || n.includes("completed")) return Check;
  if (n.includes("брошен") || n.includes("dropped")) return X;
  if (n.includes("отлож") || n.includes("hold") || n.includes("pause")) return Pause;
  if (n.includes("любим") || n.includes("fav")) return Heart;
  if (n.includes("повтор") || n.includes("rewatch")) return RotateCcw;
  return BookmarkCheck;
}

/** Colored Lucide icon for a bookmark folder. */
function FolderIcon({ name, color, size = 16 }: { name: string; color?: string | null; size?: number }): ReactNode {
  const Icon = folderIcon(name);
  return <Icon size={size} color={color ?? "var(--accent)"} />;
}

/**
 * "Add to list" menu.
 * @param props.title Title details (with `userBookmark`).
 */
function ListMenu({ title }: { title: AnimeDetails }): ReactNode {
  const { user, setDialogOpen } = useAuth();
  const qc = useQueryClient();
  const toast = useToast();
  const folders = useQuery({ queryKey: ["folders"], queryFn: ipc.folders, enabled: !!user });
  const current = folders.data?.find((f) => f.id === title.userBookmark?.status);

  /** Moves the title to a folder. */
  const setFolder = async (id: number, name: string): Promise<void> => {
    try {
      await ipc.setBookmark(title.slug_url, id);
      toast.show(`Добавлено в «${name}»`, "success");
      await qc.invalidateQueries({ queryKey: ["title", title.slug_url] });
      await qc.invalidateQueries({ queryKey: ["folders"] });
      await qc.invalidateQueries({ queryKey: ["bookmarks"] });
    } catch (e) {
      toast.show(toAppError(e).message, "error");
    }
  };

  /** Removes the bookmark. */
  const remove = async (): Promise<void> => {
    if (!title.userBookmark) return;
    try {
      await ipc.removeBookmark(title.userBookmark.id);
      toast.show("Удалено из списков", "success");
      await qc.invalidateQueries({ queryKey: ["title", title.slug_url] });
      await qc.invalidateQueries({ queryKey: ["folders"] });
    } catch (e) {
      toast.show(toAppError(e).message, "error");
    }
  };

  if (!user)
    return (
      <button className="btn" onClick={() => setDialogOpen(true)}>
        <BookmarkPlus size={16} /> В список
      </button>
    );
  const bookmarked = !!current;

  return (
    <div className="list-menu">
      <Menu
        trigger={(toggle) => (
          <button
            className={`btn list-menu-btn${bookmarked ? " in-list" : ""}`}
            onClick={toggle}
            style={bookmarked ? ({ ["--fc" as string]: current.color ?? "var(--accent)" } as CSSProperties) : undefined}
          >
            {current ? <FolderIcon name={current.name} color={current.color} /> : <BookmarkPlus size={16} />}
            <span className="list-menu-label">{current ? current.name : "В список"}</span>
            <ChevronDown size={14} className="list-menu-caret" />
          </button>
        )}
      >
        {(close) => (
          <div className="list-menu-panel">
            <div className="menu-label">Мои списки</div>
            <div className="list-menu-scroll">
              {(folders.data ?? []).map((f) => {
                const active = f.id === current?.id;
                return (
                  <MenuItem key={f.id} checked={active} onClick={() => (close(), void setFolder(f.id, f.name))}>
                    <span className="row" style={{ gap: 8, flex: 1, minWidth: 0 }}>
                      <FolderIcon name={f.name} color={f.color} />
                      <span className="list-menu-name">{f.name}</span>
                    </span>
                    {active && <Check size={14} className="list-menu-check" />}
                  </MenuItem>
                );
              })}
              {folders.data && folders.data.length === 0 && <div className="dim list-menu-empty">Папок пока нет</div>}
            </div>
            {current && (
              <>
                <div className="menu-sep" />
                <MenuItem icon={Trash2} onClick={() => (close(), void remove())}>
                  Убрать из списков
                </MenuItem>
              </>
            )}
          </div>
        )}
      </Menu>
    </div>
  );
}

/**
 * Batch download dialog: pick episodes and quality; each episode resolves its own best direct source.
 * @param props.title Title.
 * @param props.episodes Episodes.
 * @param props.open Visibility.
 * @param props.onClose Close callback.
 */
function DownloadDialog({ title, episodes, open, onClose }: { title: AnimeDetails; episodes: Episode[]; open: boolean; onClose: () => void }): ReactNode {
  const { settings } = useSettings();
  const toast = useToast();
  const [quality, setQuality] = useState<number>(1080);
  const [selected, setSelected] = useState<Set<number>>(new Set());
  const [busy, setBusy] = useState(false);

  /** Toggles one episode. */
  const toggle = (id: number): void =>
    setSelected((s) => {
      const n = new Set(s);
      if (n.has(id)) n.delete(id);
      else n.add(id);
      return n;
    });

  /** Resolves sources and queues downloads. */
  const start = async (): Promise<void> => {
    setBusy(true);
    let ok = 0;
    let skipped = 0;
    for (const ep of episodes.filter((e) => selected.has(e.id))) {
      try {
        const src = await resolveDirect({ episode: ipc.episode, resolve: ipc.resolveVideo }, ep.id, { team: settings.preferredTeam, translationType: settings.preferredTranslation }, quality);
        if (!src) {
          skipped++;
          continue;
        }
        await ipc.downloadStart({
          url: src.url,
          animeId: title.id,
          slugUrl: title.slug_url,
          title: titleName(title),
          cover: title.cover?.default ?? null,
          episodeId: ep.id,
          episodeNumber: ep.number,
          team: src.player.team?.name ?? "AniLib",
          quality: src.quality.quality,
        });
        ok++;
      } catch (e) {
        toast.show(`Серия ${ep.number}: ${toAppError(e).message}`, "error");
      }
    }
    setBusy(false);
    toast.show(`В очереди: ${ok} ${plural(ok, ["серия", "серии", "серий"])}${skipped ? `, без прямого видео: ${skipped}` : ""}`, ok ? "success" : "info");
    if (ok) onClose();
  };

  return (
    <Modal open={open} onClose={onClose} title="Скачать серии">
      <div className="stack" style={{ gap: 14 }}>
        <div className="row">
          <span className="muted">Качество</span>
          <span className="spacer" />
          <Segmented<number> label="Качество" value={quality} onChange={setQuality} options={[2160, 1080, 720, 480, 360].map((q) => ({ value: q, label: q >= 2000 ? "4K" : `${q}p` }))} />
        </div>
        <div className="row">
          <button className="btn sm" onClick={() => setSelected(new Set(episodes.map((e) => e.id)))}>
            Все
          </button>
          <button className="btn sm ghost" onClick={() => setSelected(new Set())}>
            Снять
          </button>
          <span className="spacer" />
          <span className="dim">Выбрано: {selected.size}</span>
        </div>
        <div className="episodes" style={{ maxHeight: 280, overflow: "auto" }}>
          {episodes.map((ep) => (
            <button key={ep.id} className={`episode glass ${selected.has(ep.id) ? "current" : ""}`} onClick={() => toggle(ep.id)} style={{ textAlign: "left" }}>
              <div className="episode-num">{ep.number} серия</div>
              {selected.has(ep.id) && <Check size={14} className="dl" />}
            </button>
          ))}
        </div>
        <button className="btn primary" disabled={!selected.size || busy} onClick={() => void start()}>
          {busy ? <Loader2 size={16} className="spin" /> : <Download size={16} />} Скачать
        </button>
      </div>
    </Modal>
  );
}

/**
 * Title page.
 */
export default function TitlePage(): ReactNode {
  const { slug = "" } = useParams();
  const nav = useNavigate();
  const [expanded, setExpanded] = useState(true);
  const [queueing, setQueueing] = useState(false);
  const [dlOpen, setDlOpen] = useState(false);
  const qc = useQueryClient();
  const epPrefetchTimer = useRef(0);
  useEffect(() => () => window.clearTimeout(epPrefetchTimer.current), []);
  const details = useQuery({ queryKey: ["title", slug], queryFn: () => ipc.title(slug) });
  const animeId = details.data?.id;
  const episodes = useQuery({ queryKey: ["episodes", animeId], queryFn: () => ipc.episodes(animeId ?? 0), enabled: animeId !== undefined });
  const history = useQuery({ queryKey: ["history", "title", animeId], queryFn: () => ipc.historyTitle(animeId ?? 0), enabled: animeId !== undefined });
  const relations = useQuery({ queryKey: ["relations", slug], queryFn: () => ipc.relations(slug), enabled: !!details.data });
  const similar = useQuery({ queryKey: ["similar", slug], queryFn: () => ipc.similar(slug), enabled: !!details.data });
  const allDownloads = useDownloads();
  const downloads = downloadedEpisodes(allDownloads);
  const { settings } = useSettings();
  const toast = useToast();
  const { user } = useAuth();
  const ctx = useContextMenu();

  const sorted = useMemo(() => sortEpisodes(episodes.data ?? []), [episodes.data]);
  const progress = useMemo(() => new Map((history.data ?? []).map((h) => [h.episodeId, h])), [history.data]);
  const resume = useMemo(() => [...(history.data ?? [])].sort((a, b) => b.updatedAt - a.updatedAt)[0], [history.data]);
  const thumbs = useEpisodeThumbs(sorted, !!user);
  const titleClips = useQuery({ queryKey: ["clips", "title", details.data?.id], queryFn: () => ipc.clipsList(details.data?.id ?? 0), enabled: !!details.data });
  const titleDownloads = allDownloads.filter((d) => d.animeId === details.data?.id);
  const season = {
    total: titleDownloads.length,
    done: titleDownloads.filter((d) => d.status === "done").length,
    active: titleDownloads.filter((d) => d.status === "downloading" || d.status === "queued").length,
    failed: titleDownloads.filter((d) => d.status === "error").length,
    received: titleDownloads.reduce((s, d) => s + (d.status === "done" ? d.total : d.received), 0),
    bytes: titleDownloads.reduce((s, d) => s + d.total, 0),
  };

  /** Queues every episode that is not downloaded yet (preferred team / quality). */
  const downloadSeason = async (): Promise<void> => {
    const t = details.data;
    if (!t) return;
    setQueueing(true);
    let queued = 0;
    for (const ep of sorted) {
      if (downloads.has(ep.id)) continue;
      try {
        const src = await resolveDirect({ episode: ipc.episode, resolve: ipc.resolveVideo }, ep.id, { team: settings.preferredTeam, translationType: settings.preferredTranslation }, settings.preferredQuality);
        if (!src) continue;
        await ipc.downloadStart({
          url: src.url,
          animeId: t.id,
          slugUrl: t.slug_url,
          title: titleName(t),
          cover: t.cover?.default ?? null,
          episodeId: ep.id,
          episodeNumber: ep.number,
          team: src.player.team?.name ?? "AniLib",
          quality: src.quality.quality,
        });
        queued++;
      } catch {
        /* skip episode */
      }
    }
    setQueueing(false);
    toast.show(queued ? `В загрузках: ${queued} ${plural(queued, ["серия", "серии", "серий"])}. Уведомлю, когда всё скачается` : "Все доступные серии уже скачаны", queued ? "success" : "info");
  };

  if (details.isError)
    return (
      <EmptyState icon={CloudOff} title="Не удалось открыть тайтл">
        <div className="dim">{details.error.message}</div>
        <button className="btn" onClick={() => void details.refetch()}>
          Повторить
        </button>
      </EmptyState>
    );
  const t = details.data;
  if (!t)
    return (
      <div aria-busy="true">
        <section className="hero glass">
          <Skeleton ratio="2 / 3" radius="var(--r-lg)" />
          <div className="stack" style={{ gap: 14, paddingTop: 6 }}>
            <div className="row">
              <Skeleton w={48} h={21} radius={7} />
              <Skeleton w={72} h={21} radius={7} />
              <Skeleton w={110} h={21} radius={7} />
            </div>
            <Skeleton h={30} w="55%" line />
            <Skeleton h={14} w="30%" line />
            <div className="row">
              {[64, 80, 70, 90].map((w, i) => (
                <Skeleton key={i} w={w} h={29} radius={999} />
              ))}
            </div>
            <div className="row">
              <Skeleton w={150} h={36} radius={9} />
              <Skeleton w={120} h={36} radius={9} />
            </div>
            <Skeleton h={12} w="90%" line />
            <Skeleton h={12} w="80%" line />
            <Skeleton h={12} w="60%" line />
          </div>
        </section>
        <div className="section episodes">
          {Array.from({ length: 12 }, (_, i) => (
            <Skeleton key={i} h={56} />
          ))}
        </div>
      </div>
    );
  const score = scoreOf(t);
  const first = sorted[0];

  return (
    <div>
      <section className="hero glass">
        <div className="hero-bg" style={{ backgroundImage: `url("${imgSrc(t.background?.url || t.cover?.default)}")` }} />
        <ParallaxCover className="hero-cover" src={t.cover?.default} alt={titleName(t)} eager />
        <div className="hero-info">
          <div className="row wrap" style={{ gap: 6 }}>
            {t.type && <span className="badge">{t.type.label}</span>}
            {t.status && <span className={`badge ${t.status.id === 1 ? "accent" : ""}`}>{t.status.label}</span>}
            {t.ageRestriction && <span className="badge">{t.ageRestriction.label}</span>}
            {t.releaseDateString && <span className="badge">{t.releaseDateString}</span>}
          </div>
          <h1 className="hero-title">
            {titleName(t)}
          </h1>
          {altName(t) && <div className="hero-alt">{altName(t)}</div>}
          <div className="row wrap">
            {score > 0 && (
              <span className="score">
                <Star size={16} fill="currentColor" /> {score.toFixed(2)} <span className="dim" style={{ fontSize: 12, fontWeight: 500 }}>{t.rating?.votesFormated}</span>
              </span>
            )}
            {t.publisher[0] && <span className="muted">{t.publisher.map((p) => p.rus_name || p.name).join(", ")}</span>}
            {episodes.data && <span className="muted">{episodes.data.length} {plural(episodes.data.length, ["серия", "серии", "серий"])}</span>}
          </div>
          <div className="chips">
            {t.genres.map((g) => (
              <button key={g.id} className="chip" onClick={() => nav(`/catalog?genres=${g.id}`)}>
                {g.name}
              </button>
            ))}
          </div>
          <div className="row wrap hero-actions">
            {resume ? (
              <button className="btn primary" onClick={() => nav(`/watch/${t.slug_url}/${resume.episodeId}?t=${Math.floor(resume.position)}`)}>
                <Play size={16} fill="currentColor" /> Продолжить · {resume.episodeNumber} серия
              </button>
            ) : first ? (
              <button className="btn primary" onClick={() => nav(`/watch/${t.slug_url}/${first.id}`)}>
                <Play size={16} fill="currentColor" /> Смотреть
              </button>
            ) : null}
            <ListMenu title={t} />
            {sorted.length > 0 && (
              <button className="btn" disabled={queueing} onClick={() => void downloadSeason()} title="Скачать все серии в предпочитаемом качестве и озвучке">
                {queueing ? <Loader2 size={16} className="spin" /> : <Download size={16} />} Скачать сезон
              </button>
            )}
            {sorted.length > 0 && (
              <button className="btn ghost" onClick={() => setDlOpen(true)}>
                Выбрать серии…
              </button>
            )}
          </div>
          {season.total > 0 && (
            <div className="season-bar">
              <div className="row">
                <b style={{ flex: 1 }}>
                  {season.done === season.total ? "Сезон скачан" : "Загрузка сезона"} · {season.done} из {season.total}
                </b>
                <span className="dim">
                  {formatBytes(season.received)}
                  {season.bytes ? ` из ${formatBytes(season.bytes)}` : ""}
                </span>
                {season.active > 0 && (
                  <button className="btn ghost sm" onClick={() => titleDownloads.forEach((d) => (d.status === "downloading" || d.status === "queued") && void ipc.downloadCancel(d.id))}>
                    Пауза
                  </button>
                )}
                <button
                  className="btn ghost sm danger"
                  onClick={() =>
                    void ipc.downloadRemoveTitle(t.id, true).then((n) => toast.show(`Удалено загрузок: ${n}`, "success"))
                  }
                >
                  <Trash2 size={13} /> Удалить
                </button>
              </div>
              <div className="progress">
                <i style={{ width: `${season.bytes ? (season.received / season.bytes) * 100 : (season.done / season.total) * 100}%` }} />
              </div>
              {season.failed > 0 && <div className="dim" style={{ fontSize: 12 }}>С ошибкой: {season.failed} — повторятся автоматически или через «Скачать сезон».</div>}
            </div>
          )}
          {t.description && (
            <>
              <div className={`desc ${expanded || t.description.length < 520 ? "" : "clamped"}`}>{t.description}</div>
              {t.description.length >= 520 && (
                <button className="btn ghost sm desc-toggle" onClick={() => setExpanded((v) => !v)}>
                  {expanded ? "Свернуть описание" : "Показать полностью"}
                </button>
              )}
            </>
          )}
        </div>
      </section>

      <section className="section">
        <div className="section-head">
          <h2 className="h2">Серии</h2>
          {t.episodes_schedule[0] && <span className="dim">Следующая: {t.episodes_schedule[0].number} серия · {new Date(t.episodes_schedule[0].airing_at).toLocaleString("ru-RU", { day: "numeric", month: "long", hour: "2-digit", minute: "2-digit" })}</span>}
        </div>
        {episodes.isPending && (
          <div className="ep-tiles">
            {Array.from({ length: 10 }, (_, i) => (
              <div key={i} className="stack" style={{ gap: 6 }}>
                <Skeleton ratio="16 / 9" radius={10} />
                <Skeleton h={10} w="60%" line />
              </div>
            ))}
          </div>
        )}
        {episodes.data?.length === 0 && <div className="dim">Серии ещё не вышли</div>}
        <div className="ep-tiles">
          {sorted.map((ep, i) => {
            const p = progress.get(ep.id);
            const frac = p && p.duration ? p.position / p.duration : 0;
            const watchUrl = `/watch/${t.slug_url}/${ep.id}${p && frac < 0.9 ? `?t=${Math.floor(p.position)}` : ""}`;
            const thumb = thumbs.get(ep.id);
            return (
              <button
                key={ep.id}
                className={`ep-tile ${frac >= 0.9 ? "watched" : ""}`}
                style={{ animationDelay: `${Math.min(i, 24) * 18}ms` }}
                onMouseEnter={() => {
                  window.clearTimeout(epPrefetchTimer.current);
                  epPrefetchTimer.current = window.setTimeout(() => {
                    void qc.prefetchQuery({ queryKey: ["episode", ep.id], queryFn: () => ipc.episode(ep.id), staleTime: 5 * 60_000 });
                  }, 120);
                }}
                onMouseLeave={() => window.clearTimeout(epPrefetchTimer.current)}
                onClick={() => {
                  window.clearTimeout(epPrefetchTimer.current);
                  nav(watchUrl);
                }}
                onContextMenu={ctx.handler(() => [
                  { label: p && frac < 0.9 ? `Продолжить с ${Math.floor(p.position / 60)}:${String(Math.floor(p.position % 60)).padStart(2, "0")}` : "Смотреть", icon: "play", run: () => nav(watchUrl) },
                  { label: "Смотреть с начала", icon: "play", run: () => nav(`/watch/${t.slug_url}/${ep.id}`) },
                  "sep",
                  { label: "Открыть на сайте", icon: "external", run: () => void openUrl(`https://v5.animelib.org/ru/anime/${t.slug_url}/watch?episode=${ep.id}`) },
                  { label: "Копировать ссылку", icon: "link", run: () => ctx.copy(`https://v5.animelib.org/ru/anime/${t.slug_url}/watch?episode=${ep.id}`) },
                ], `Серия ${ep.number}`)}
              >
                <span className="ep-thumb">
                  {thumb ? (
                    settings.parallax.enabled && settings.parallax.episodeThumbs ? (
                      <ParallaxCover src={thumb} thumbEpisodeId={ep.id} className="ep-thumb-img" interactive="parent" />
                    ) : (
                      <img src={thumb} alt="" loading="lazy" className="ep-thumb-img" />
                    )
                  ) : (
                    <span className="ep-thumb-num">{ep.number}</span>
                  )}
                  {thumb && <span className="ep-num-badge">{ep.number}</span>}
                  {downloads.has(ep.id) && <Download size={12} className="dl-mark" aria-label="Скачано" />}
                  {frac > 0 && <span className="bar" style={{ width: `${Math.round(frac * 100)}%` }} />}
                </span>
                <span className="ep-tile-meta">
                  <b>Серия {ep.number}</b>
                  {ep.name ? <span className="dim">{ep.name}</span> : ep.season !== "1" ? <span className="dim">Сезон {ep.season}</span> : null}
                </span>
              </button>
            );
          })}
        </div>
      </section>

      {(relations.data ?? []).some((r) => r.media.model === "anime" || r.media.slug_url.endsWith("-anime")) && (
        <section className="section">
          <div className="section-head">
            <h2 className="h2">Связанное</h2>
          </div>
          <div className="scroller">
            {relations.data?.filter((r) => r.media.model === "anime" || r.media.slug_url.endsWith("-anime")).map((r, i) => (
              <AnimeCard key={r.media.id} anime={r.media} index={i} meta={r.related_type?.label ?? ""} />
            ))}
          </div>
        </section>
      )}
      {(similar.data?.length ?? 0) > 0 && (
        <section className="section">
          <div className="section-head">
            <h2 className="h2">Похожее</h2>
          </div>
          <div className="scroller">
            {similar.data?.map((s, i) => <AnimeCard key={s.media.id} anime={s.media} index={i} />)}
          </div>
        </section>
      )}
      {(titleClips.data?.length ?? 0) > 0 && (
        <section className="section">
          <div className="section-head">
            <h2 className="h2">Мои клипы</h2>
            <span className="dim">{titleClips.data?.length}</span>
          </div>
          <ClipGrid clips={titleClips.data ?? []} showTitle={false} />
        </section>
      )}
      <section className="section glass panel">
        <div className="section-head">
          <h2 className="h2">Обсуждение</h2>
        </div>
        <Comments postId={t.id} postType="anime" />
      </section>
      {dlOpen && <DownloadDialog title={t} episodes={sorted} open={dlOpen} onClose={() => setDlOpen(false)} />}
    </div>
  );
}
