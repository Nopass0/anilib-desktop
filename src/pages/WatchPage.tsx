/**
 * Watch page.
 *
 * Layout: a large player sized to the window height (theater mode hides the side panel), an info
 * bar with actions, the picture filter panel, tabs with episode comments / title discussion /
 * checkpoints, and a side panel with episode thumbnails and voice-over / subtitle teams.
 *
 * Flow: episode → ranked players → for direct (own CDN) players the chosen quality is resolved and
 * opened through the Rust proxy. After playback starts the next N episodes are prefetched (same
 * team, max quality). Progress is saved every 5 s and the episode auto-resumes where it stopped.
 * @module pages/WatchPage
 */
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowLeft, AudioLines, Bookmark, CloudOff, Mic, SlidersHorizontal, Scissors, Subtitles, Trash2, Tv, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { useNavigate, useParams, useSearchParams } from "react-router-dom";
import { Comments } from "../components/Comments";
import { ParallaxCover } from "../components/ParallaxCover";
import { EmptyState, RowSkeletons, Segmented, Skeleton } from "../components/ui";
import { onBackend } from "../lib/events";
import { episodeLabel, formatTime, titleName } from "../lib/format";
import { ipc, toAppError } from "../lib/ipc";
import { isDirect, nextEpisodes, pickQuality, prevEpisode, qualityLabel, rankPlayers, sortEpisodes } from "../lib/player";
import { resolveDirect } from "../lib/source";
import { useEpisodeThumbs } from "../lib/thumbs";
import type { AssetProgress, Checkpoint, Episode, Player } from "../lib/types";
import { FilterPanel } from "../player/FilterPanel";
import { AudioPanel } from "../player/AudioPanel";
import { ClipPanel, useClipEditor } from "../player/ClipEditor";
import { renderClip } from "../lib/clipRender";
import { outputSize } from "../lib/clip";
import { parseSubtitles, subtitleSourcesOf, type Cue } from "../lib/subtitles";
import { maxQuality } from "../lib/player";
import { PlayerGate } from "../player/PlayerGate";
import { OpeningMarker } from "../player/OpeningMarker";
import { VideoPlayer } from "../player/VideoPlayer";
import { useAuth } from "../state/auth";
import { useContextMenu } from "../state/contextMenu";
import { useSettings } from "../state/settings";
import { useToast } from "../state/toast";

/**
 * Label of a player in the team list.
 * @param p Player.
 */
export function playerLabel(p: Player): string {
  return p.team?.name ?? (p.player === "Kodik" ? "Kodik" : "AniLib");
}

/** Shared empty cue list (stable reference). */
const NO_CUES: readonly Cue[] = [];

/** Tab of the studio panel under the player. */
export type StudioTab = "picture" | "audio" | "clip";

/**
 * Splits players into voice-over and subtitle groups, keeping rank order.
 * @param players Ranked players.
 * @returns `[voice, subs]`.
 */
export function groupPlayers(players: readonly Player[]): [Player[], Player[]] {
  return [players.filter((p) => p.translation_type?.id !== 1), players.filter((p) => p.translation_type?.id === 1)];
}

/** Under-player tabs. */
type InfoTab = "episode" | "title" | "marks";
/** Side panel tabs. */
type SideTab = "episodes" | "teams";

/**
 * One team row.
 * @param props.p Player.
 * @param props.current Selected.
 * @param props.onPick Selection callback.
 */
function TeamRow({ p, current, onPick }: { p: Player; current: boolean; onPick: () => void }): ReactNode {
  const best = Math.max(0, ...(p.video?.quality.map((v) => v.quality) ?? []));
  return (
    <button className={`team-row ${current ? "current" : ""}`} onClick={onPick}>
      {p.translation_type?.id === 1 ? <Subtitles size={15} /> : <Mic size={15} />}
      <span className="team-name">{playerLabel(p)}</span>
      {isDirect(p) ? <span className={`q-badge ${best >= 2000 ? "uhd" : ""}`}>{qualityLabel(best)}</span> : <span className="q-badge ext">Kodik</span>}
    </button>
  );
}

/**
 * Episode row with thumbnail.
 * @param props.ep Episode.
 * @param props.current Selected.
 * @param props.thumb Thumbnail URL.
 * @param props.onPick Navigate.
 */
function EpisodeRow({ ep, current, thumb, parallaxOn, onPick }: { ep: Episode; current: boolean; thumb: string | undefined; parallaxOn: boolean; onPick: () => void }): ReactNode {
  return (
    <button className={`ep-row ${current ? "current" : ""}`} onClick={onPick} ref={(el) => {
      if (current) el?.scrollIntoView({ block: "nearest" });
    }}>
      <span className="ep-thumb">
        {thumb ? (
          parallaxOn ? (
            <ParallaxCover src={thumb} thumbEpisodeId={ep.id} className="ep-thumb-img" interactive="parent" />
          ) : (
            <img src={thumb} alt="" loading="lazy" className="ep-thumb-img" />
          )
        ) : (
          <span className="ep-thumb-num">{ep.number}</span>
        )}
      </span>
      <span className="ep-row-text">
        <b>Серия {ep.number}</b>
        {ep.name ? <span className="dim">{ep.name}</span> : ep.season !== "1" ? <span className="dim">Сезон {ep.season}</span> : null}
      </span>
    </button>
  );
}

/**
 * Watch page.
 */
export default function WatchPage(): ReactNode {
  const { slug = "", episodeId: epParam = "" } = useParams();
  const episodeId = Number(epParam);
  const [search] = useSearchParams();
  const linkStart = Number(search.get("t")) || 0;
  const nav = useNavigate();
  const qc = useQueryClient();
  const toast = useToast();
  const ctx = useContextMenu();
  const { settings, update } = useSettings();
  const { user, setDialogOpen } = useAuth();
  const [playerId, setPlayerId] = useState<number | null>(null);
  const [quality, setQuality] = useState<number>(settings.preferredQuality);
  const [cached, setCached] = useState<Array<[number, number]>>([]);
  const [prefetch, setPrefetch] = useState<{ have: number; total: number } | null>(null);
  const [started, setStarted] = useState(false);
  const [external, setExternal] = useState(false);
  const [filtersOpen, setFiltersOpen] = useState(false);
  const [audioOpen, setAudioOpen] = useState(false);
  const [videoEl, setVideoEl] = useState<HTMLVideoElement | null>(null);
  const [clipOn, setClipOn] = useState(false);
  const [clipBusy, setClipBusy] = useState(false);
  const [clipProgress, setClipProgress] = useState(0);
  const clipAbort = useRef<AbortController | null>(null);
  const [subSource, setSubSource] = useState<string | null | undefined>(undefined);
  const [lightsOff, setLightsOff] = useState(false);
  const [autoNight, setAutoNight] = useState(false);
  const [theater, setTheater] = useState(() => localStorage.getItem("anilib.theater") === "1");
  const [infoTab, setInfoTab] = useState<InfoTab>("episode");
  const [sideTab, setSideTab] = useState<SideTab>("episodes");

  const details = useQuery({ queryKey: ["title", slug], queryFn: () => ipc.title(slug) });
  const animeId = details.data?.id;
  const episodes = useQuery({ queryKey: ["episodes", animeId], queryFn: () => ipc.episodes(animeId ?? 0), enabled: animeId !== undefined });
  const episode = useQuery({ queryKey: ["episode", episodeId], queryFn: () => ipc.episode(episodeId), enabled: episodeId > 0 });
  const history = useQuery({ queryKey: ["history", "title", animeId], queryFn: () => ipc.historyTitle(animeId ?? 0), enabled: animeId !== undefined, staleTime: 0 });
  const openingQ = useQuery({ queryKey: ["opening", animeId], queryFn: () => ipc.openingGet(animeId ?? 0), enabled: animeId !== undefined });
  const marks = useQuery({ queryKey: ["checkpoints", animeId], queryFn: () => ipc.checkpointList(animeId ?? 0), enabled: animeId !== undefined });

  const sorted = useMemo(() => sortEpisodes(episodes.data ?? []), [episodes.data]);
  const thumbs = useEpisodeThumbs(sorted, !!user);
  const players = useMemo(
    () => rankPlayers(episode.data?.players ?? [], { team: settings.preferredTeam, translationType: settings.preferredTranslation }),
    [episode.data, settings.preferredTeam, settings.preferredTranslation],
  );
  const [voice, subs] = groupPlayers(players);
  const player = players.find((p) => p.id === playerId) ?? players[0] ?? null;
  const direct = player && isDirect(player) ? player : null;
  const q = direct?.video ? pickQuality(direct.video.quality, quality) : null;

  // Resume position: link `?t=` wins; otherwise continue where this episode was left (unless finished).
  const saved = history.data?.find((h) => h.episodeId === episodeId);
  const resumeAt = linkStart || (saved && saved.position > 30 && saved.duration - saved.position > 120 ? saved.position : 0);
  const episodeMarks = (marks.data ?? []).filter((m) => m.episodeId === episodeId);

  useEffect(() => {
    setPlayerId(null);
    setCached([]);
    setStarted(false);
    setExternal(false);
  }, [episodeId]);

  useEffect(() => {
    try {
      localStorage.setItem("anilib.theater", theater ? "1" : "0");
    } catch {
      /* storage unavailable */
    }
  }, [theater]);

  // Resolve + open the stream through the Rust proxy.
  const stream = useQuery({
    queryKey: ["stream", direct?.id, q?.href],
    queryFn: async () => {
      if (!direct || !q) throw new Error("no direct source");
      const url = await ipc.resolveVideo(direct.video_domain, q.href);
      return { url, info: await ipc.openStream(url) };
    },
    enabled: !!direct && !!q,
    staleTime: Infinity,
    gcTime: 5 * 60_000,
  });

  // Subtitle sources from every player of the episode (one per player, ASS preferred: same timing, karaoke tags).
  // Ids of subtitle files that turned out to contain no text (some teams upload placeholders).
  const [emptySubs, setEmptySubs] = useState<ReadonlySet<string>>(() => new Set());
  const subtitleSources = useMemo(
    () => subtitleSourcesOf(players, playerLabel).map((s) => (emptySubs.has(s.id) ? { ...s, label: `${s.label} · пустой файл` } : s)),
    [players, emptySubs],
  );
  // Default: on for subtitle-type players; prefer the player's own file, else any file with text.
  const usable = subtitleSources.filter((s) => !emptySubs.has(s.id));
  const autoSub =
    settings.subtitles.enabled && player?.translation_type?.id === 1 ? (usable.find((s) => s.playerId === player.id)?.id ?? usable[0]?.id ?? null) : null;
  const activeSub = subSource === undefined ? autoSub : subSource;
  const subMeta = subtitleSources.find((s) => s.id === activeSub);
  const subtitleQ = useQuery({
    queryKey: ["subtitles", subMeta?.src],
    queryFn: async () => {
      const text = await ipc.subtitleFetch(subMeta?.src ?? "");
      return parseSubtitles(text, subMeta?.format ?? "vtt");
    },
    enabled: !!subMeta,
    staleTime: Infinity,
  });
  useEffect(() => {
    setSubSource(undefined);
    setEmptySubs(new Set());
  }, [episodeId]);
  // A chosen file without any cue: remember it and, if it was picked automatically, fall back to another one.
  useEffect(() => {
    if (!activeSub || !subtitleQ.data || subtitleQ.data.length > 0) return;
    setEmptySubs((prev) => (prev.has(activeSub) ? prev : new Set([...prev, activeSub])));
  }, [activeSub, subtitleQ.data]);
  useEffect(() => {
    if (!import.meta.env.DEV || !episode.data) return;
    void ipc.debugLog(`subs ep=${episodeId} players=${players.length} withSubs=${players.filter((p) => (p.subtitles ?? []).length > 0).map((p) => p.id).join(",")} sources=${subtitleSources.length} active=${String(activeSub)} cues=${subtitleQ.data?.length ?? "-"} err=${String(subtitleQ.error ?? "")}`).catch(() => undefined);
  }, [episode.data, episodeId, players, subtitleSources.length, activeSub, subtitleQ.data, subtitleQ.error]);

  // Clip editor.
  const editorEpisode = useMemo(() => ({ id: episodeId ?? 0, number: episode.data?.number ?? "", cues: subtitleQ.data ?? NO_CUES }), [episodeId, episode.data?.number, subtitleQ.data]);
  const clip = useClipEditor(videoEl?.duration || 0, settings.clips, videoEl?.currentTime ?? 0, editorEpisode);
  // Montage survives episode switches: on a new episode make (or pick) a fragment of it.
  const ensureLocal = clip.ensureLocal;
  useEffect(() => {
    if (clipOn) ensureLocal(videoEl?.currentTime ?? 0);
  }, [episodeId, clipOn, ensureLocal, videoEl]);
  /** Opens/closes clip mode around the current moment. */
  // The editor keeps its fragments while switching studio tabs and episodes (montage across
  // episodes); it starts fresh the first time it is opened.
  const clipStarted = useRef(false);
  const toggleClip = useCallback(() => {
    setClipOn((on) => {
      if (!on && !clipStarted.current) {
        clip.reset(videoEl?.currentTime ?? 0);
        clipStarted.current = true;
      }
      if (!on) {
        setAudioOpen(false);
        setFiltersOpen(false);
      }
      return !on;
    });
  }, [clip, videoEl]);
  /** Studio tab currently shown under the player. */
  const studio: StudioTab | null = clipOn ? "clip" : filtersOpen ? "picture" : audioOpen ? "audio" : null;
  /** Switches the studio panel to a tab (or closes it). */
  const openStudio = (tab: StudioTab | null): void => {
    if (tab === "clip" && !clipOn) toggleClip();
    else if (tab !== "clip") setClipOn(false);
    setFiltersOpen(tab === "picture");
    setAudioOpen(tab === "audio");
  };
  /** Renders and saves the clip. */
  const exportClip = async (): Promise<void> => {
    if (!direct?.video || !details.data || !episode.data) return toast.show("Клип можно сделать только из плеера AniLib", "error");
    const s = clip.state;
    const best = maxQuality(direct.video.quality);
    if (!best) return;
    videoEl?.pause();
    setClipBusy(true);
    setClipProgress(0);
    const abort = new AbortController();
    clipAbort.current = abort;
    try {
      const src = (await ipc.openStream(await ipc.resolveVideo(direct.video_domain, best.href))).streamUrl;
      // Fragments from other episodes: best stream of the same team (or the best direct player).
      const streams = new Map<number, string>([[episode.data.id, src]]);
      for (const seg of s.segments) {
        const id = seg.episodeId;
        if (!id || streams.has(id)) continue;
        const ep = await ipc.episode(id);
        const ranked = rankPlayers(ep.players ?? [], { team: direct.team?.name ?? settings.preferredTeam, translationType: settings.preferredTranslation }).filter(isDirect);
        const pl = ranked.find((x) => x.team?.id === direct.team?.id) ?? ranked[0];
        const q2 = pl?.video ? maxQuality(pl.video.quality) : null;
        if (!pl || !q2) throw new Error(`В серии ${ep.number} нет плеера AniLib для монтажа`);
        streams.set(id, (await ipc.openStream(await ipc.resolveVideo(pl.video_domain, q2.href))).streamUrl);
      }
      const segments = s.segments.map((x) => ({ ...x, src: streams.get(x.episodeId ?? episode.data.id) ?? src, cues: s.subtitles ? (x.cues ?? []) : [] }));
      const episodesUsed = [...new Set(s.segments.map((x) => x.episodeNumber).filter(Boolean))];
      const size = outputSize(s.height);
      const team = direct.team?.name ?? "AniLib";
      const res = await renderClip(
        {
          src,
          start: s.start,
          end: s.end,
          keys: s.keys,
          crop: s.crop,
          width: size.width,
          height: size.height,
          fps: s.fps,
          bitrate: settings.clips.bitrate,
          transition: s.transition,
          blurFill: settings.clips.blurFill,
          cues: s.subtitles ? (subtitleQ.data ?? []) : [],
          subStyle: { ...settings.subtitles, karaoke: s.karaoke },
          caption: s.watermark
            ? { title: s.caption || title, line: `${episodesUsed.length > 1 ? `Серии ${episodesUsed.join(", ")}` : `Серия ${episode.data.number}`} · ${team} · ${qualityLabel(best.quality)}` }
            : null,
          font: "Onest Variable, Segoe UI, sans-serif",
          segments,
        },
        setClipProgress,
        abort.signal,
      );
      const rec = await ipc.clipSave(new Uint8Array(await res.blob.arrayBuffer()), {
        animeId: details.data.id,
        slugUrl: details.data.slug_url,
        title,
        cover: details.data.cover?.default ?? null,
        episodeId: episode.data.id,
        episodeNumber: episode.data.number,
        team,
        quality: best.quality,
        start: Math.min(...s.segments.map((x) => x.start)),
        end: Math.max(...s.segments.map((x) => x.end)),
        width: size.width,
        height: size.height,
        ext: res.ext,
        caption: s.caption,
      });
      if (res.cover) await ipc.userImageSave("clips", rec.id, new Uint8Array(await res.cover.arrayBuffer())).catch(() => undefined);
      await qc.invalidateQueries({ queryKey: ["clips"] });
      toast.show(`Клип сохранён (${formatTime(s.end - s.start)}, ${size.width}×${size.height}) — раздел «Клипы»`, "success");
    } catch (e) {
      if (!(e instanceof DOMException && e.name === "AbortError")) toast.show(`Клип не сохранился: ${toAppError(e).message}`, "error");
    } finally {
      setClipBusy(false);
      clipAbort.current = null;
    }
  };

  // Light low-quality stream for seek-bar frame previews (no read-ahead → cheap).
  const lowest = direct?.video ? [...direct.video.quality].sort((a, b) => a.quality - b.quality)[0] : undefined;
  const preview = useQuery({
    queryKey: ["preview-stream", direct?.id, lowest?.href],
    queryFn: async () => (await ipc.openStream(await ipc.resolveVideo(direct?.video_domain ?? null, lowest?.href ?? ""), true)).streamUrl,
    enabled: settings.seekPreview && !!direct && !!lowest,
    staleTime: Infinity,
  });

  // "Lights off": dim the app around the player and (optionally) other monitors.
  useEffect(() => {
    if (!lightsOff || !settings.dimOtherScreens) return;
    void ipc.dimScreens(true, settings.dimOpacity).catch(() => undefined);
    return () => void ipc.dimScreens(false, 0).catch(() => undefined);
  }, [lightsOff, settings.dimOtherScreens, settings.dimOpacity]);

  // Cache map + prefetch progress.
  useEffect(() => {
    const assetId = stream.data?.info.assetId;
    if (assetId) void ipc.mediaProgress(assetId).then((p) => p && setCached(p.spans));
    const off = onBackend("media://progress", (list: AssetProgress[]) => {
      const mine = list.find((p) => p.assetId === assetId);
      if (mine) setCached(mine.spans);
      const pre = list.filter((p) => p.role === "prefetch");
      if (pre.length) setPrefetch({ have: pre.reduce((s, p) => s + p.have, 0), total: pre.reduce((s, p) => s + p.total, 0) });
    }).catch(() => () => undefined);
    return () => void off.then((f) => f());
  }, [stream.data?.info.assetId]);

  // Prefetch the next episodes once playback has started.
  useEffect(() => {
    if (!started || settings.prefetchCount <= 0 || !direct) return;
    let alive = true;
    const next = nextEpisodes(sorted, episodeId, settings.prefetchCount);
    const prefs = { team: direct.team?.name ?? settings.preferredTeam, translationType: direct.translation_type?.id ?? settings.preferredTranslation };
    void (async () => {
      const urls: string[] = [];
      for (const ep of next) {
        try {
          const src = await resolveDirect({ episode: ipc.episode, resolve: ipc.resolveVideo }, ep.id, prefs, settings.prefetchMaxQuality ? "max" : quality);
          if (src) urls.push(src.url);
        } catch {
          /* skip */
        }
      }
      if (alive && urls.length) await ipc.prefetch(urls).catch(() => undefined);
    })();
    return () => {
      alive = false;
    };
  }, [started, episodeId, direct, sorted, settings.prefetchCount, settings.prefetchMaxQuality, settings.preferredTeam, settings.preferredTranslation, quality]);

  useEffect(() => () => void ipc.stopPrefetch().catch(() => undefined), []);

  const next = nextEpisodes(sorted, episodeId, 1)[0] ?? null;
  const prev = prevEpisode(sorted, episodeId);
  const goTo = useCallback((id: number, t?: number) => nav(`/watch/${slug}/${id}${t ? `?t=${Math.floor(t)}` : ""}`), [nav, slug]);

  /** Saves local progress. */
  const saveProgress = useCallback(
    (position: number, duration: number) => {
      if (!details.data || !episode.data || !Number.isFinite(duration) || duration <= 0) return;
      if (!started && position > 1) setStarted(true);
      void ipc
        .historySave({
          animeId: details.data.id,
          slugUrl: details.data.slug_url,
          title: titleName(details.data),
          cover: details.data.cover?.default ?? null,
          episodeId: episode.data.id,
          episodeNumber: episode.data.number,
          position,
          duration,
          updatedAt: Date.now(),
        })
        .catch(() => undefined);
    },
    [details.data, episode.data, started],
  );

  useEffect(() => {
    if (!stream.data) return;
    const t = window.setTimeout(() => setStarted(true), 15_000);
    return () => window.clearTimeout(t);
  }, [stream.data]);

  /** Chooses a team and remembers it as preferred. */
  const choosePlayer = (p: Player): void => {
    setPlayerId(p.id);
    setExternal(false);
    void update({ preferredTeam: p.team?.name ?? null, preferredTranslation: p.translation_type?.id ?? null });
  };

  /** Saves a checkpoint. */
  const addCheckpoint = useCallback(
    async (time: number) => {
      if (!details.data || !episode.data) return;
      try {
        const cp: Checkpoint = {
          id: "",
          animeId: details.data.id,
          slugUrl: details.data.slug_url,
          title: titleName(details.data),
          episodeId: episode.data.id,
          episodeNumber: episode.data.number,
          time,
          note: "",
          createdAt: 0,
        };
        const saved = await ipc.checkpointAdd(cp);
        // Snapshot of the moment for the "Моменты" page.
        if (videoEl?.videoWidth) {
          const c = document.createElement("canvas");
          c.width = 480;
          c.height = Math.round((480 * videoEl.videoHeight) / videoEl.videoWidth);
          c.getContext("2d")?.drawImage(videoEl, 0, 0, c.width, c.height);
          const blob = await new Promise<Blob | null>((r) => c.toBlob(r, "image/jpeg", 0.82));
          if (blob) await ipc.userImageSave("moments", saved.id, new Uint8Array(await blob.arrayBuffer())).catch(() => undefined);
        }
        await qc.invalidateQueries({ queryKey: ["checkpoints", details.data.id] });
        toast.show(`Метка: серия ${episode.data.number}, ${formatTime(time)}`, "success");
      } catch (e) {
        toast.show(toAppError(e).message, "error");
      }
    },
    [details.data, episode.data, qc, toast, videoEl],
  );

  /** Downloads the current episode in the current quality. */
  const download = async (): Promise<void> => {
    if (!stream.data || !details.data || !episode.data || !direct || !q) return;
    try {
      await ipc.downloadStart({
        url: stream.data.url,
        animeId: details.data.id,
        slugUrl: details.data.slug_url,
        title: titleName(details.data),
        cover: details.data.cover?.default ?? null,
        episodeId: episode.data.id,
        episodeNumber: episode.data.number,
        team: direct.team?.name ?? "AniLib",
        quality: q.quality,
      });
      toast.show(`Серия ${episode.data.number} добавлена в загрузки (${qualityLabel(q.quality)})`, "success");
    } catch (e) {
      toast.show(toAppError(e).message, "error");
    }
  };

  if (details.isError || episode.isError)
    return (
      <EmptyState icon={CloudOff} title="Не удалось загрузить серию">
        <div className="dim">{(details.error ?? episode.error)?.message}</div>
      </EmptyState>
    );

  const iframe = !direct && player?.src ? (player.src.startsWith("//") ? `https:${player.src}` : player.src) : null;
  const prefetchText = prefetch && prefetch.total > 0 && settings.prefetchCount > 0 ? `Предзагрузка: ${Math.round((prefetch.have / prefetch.total) * 100)}%` : null;
  const statusText = stream.data?.info.offline ? "Офлайн · из загрузок" : prefetchText;
  const title = details.data ? titleName(details.data) : "";

  return (
    <div className={`watch2 ${theater ? "theater" : ""} ${lightsOff ? "lights-off" : ""}`}>
      {lightsOff && <div className="lights-overlay" style={{ opacity: settings.dimOpacity }} onClick={() => setLightsOff(false)} title="Включить свет" />}
      <div className="watch-main">
        <div className="player-wrap">
          {details.data && episode.data && !direct && !(external && iframe) && players.length > 0 ? (
            <PlayerGate
              reason={!user && !players.some(isDirect) ? "login" : "no-direct"}
              cover={details.data.background?.url || details.data.cover?.default || null}
              onLogin={() => setDialogOpen(true)}
              onExternal={iframe ? () => setExternal(true) : null}
            />
          ) : details.data && episode.data ? (
            <VideoPlayer
              streamUrl={stream.data?.info.streamUrl ?? null}
              iframeUrl={iframe}
              title={title}
              subtitle={`${episodeLabel(episode.data, true)}${player ? ` · ${playerLabel(player)}` : ""}`}
              subtitles={direct?.subtitles ?? []}
              qualities={direct?.video?.quality ?? []}
              quality={q?.quality ?? quality}
              onQuality={(v) => {
                setQuality(v);
                void update({ preferredQuality: v });
              }}
              startAt={resumeAt}
              resumedFrom={linkStart ? null : resumeAt || null}
              cached={cached}
              status={statusText}
              hasNext={!!next}
              hasPrev={!!prev}
              onNext={() => next && goTo(next.id)}
              onPrev={() => prev && goTo(prev.id)}
              onProgress={saveProgress}
              onDownload={direct ? () => void download() : undefined}
              autoplayNext={settings.autoplayNext}
              skipSeconds={settings.skipSeconds}
              filter={settings.videoFilter}
              onVideo={setVideoEl}
              subtitleCues={subtitleQ.data ?? []}
              subtitleStyle={settings.subtitles}
              subtitleSources={subtitleSources}
              subtitleSource={activeSub}
              onSubtitleSource={setSubSource}
              onSubtitleOffset={(d) => void update({ subtitles: { ...settings.subtitles, offset: Math.round((settings.subtitles.offset + d) * 100) / 100 } })}
              clip={clipOn ? clip : null}
              onClipMode={direct ? toggleClip : undefined}
              audio={settings.audio}
              audioOpen={audioOpen}
              onToggleAudio={() => openStudio(audioOpen ? null : "audio")}
              previewSrc={preview.data ?? null}
              seekStep={settings.seekStep}
              autoSkipOpening={settings.autoSkipOpening}
              opening={openingQ.data ?? null}
              lightsOff={lightsOff}
              onToggleLights={() => setLightsOff((v) => !v)}
              onPip={(time) => {
                if (stream.data) void ipc.pipOpen(stream.data.info.streamUrl, `${title} · ${episode.data?.number ?? ""} серия`, time, subMeta ? { src: subMeta.src, format: subMeta.format } : null).catch((e: unknown) => toast.show(toAppError(e).message, "error"));
              }}
              onAutoNight={setAutoNight}
              markers={episodeMarks.map((m) => m.time)}
              onCheckpoint={(t) => void addCheckpoint(t)}
              filtersOpen={filtersOpen}
              onToggleFilters={() => openStudio(filtersOpen ? null : "picture")}
              theater={theater}
              onToggleTheater={() => setTheater((v) => !v)}
              ocr={settings.ocr}
              screenshotName={`${title} E${episode.data.number}`}
              notify={toast.show}
            />
          ) : (
            <Skeleton ratio="16 / 9" radius="var(--r-xl)" />
          )}
        </div>

        {stream.isError && <div className="glass panel" style={{ color: "var(--danger)" }}>Видео не открылось: {stream.error.message}</div>}
        {episode.data && players.length === 0 && <EmptyState icon={Tv} title="У этой серии пока нет плееров" />}

        {details.data && episode.data && (
          <div className="watch-info">
            <button className="nav-btn" aria-label="К тайтлу" onClick={() => nav(`/title/${details.data.slug_url}`)}>
              <ArrowLeft size={15} strokeWidth={2} />
            </button>
            <div className="watch-title">
              <b>{title}</b>
              <span className="dim">
                {episodeLabel(episode.data, true)}
                {player ? ` · ${playerLabel(player)}` : ""}
                {q ? ` · ${qualityLabel(q.quality)}` : ""}
              </span>
            </div>
            <span className="spacer" />
            {direct && animeId !== undefined && (
              <OpeningMarker
                animeId={animeId}
                episodeId={episodeId ?? 0}
                video={videoEl}
                streamUrl={stream.data?.info.streamUrl ?? null}
                mark={openingQ.data ?? null}
                autoSkip={settings.autoSkipOpening}
                onAutoSkip={(v) => void update({ autoSkipOpening: v })}
                onChanged={() => void openingQ.refetch()}
                notify={toast.show}
              />
            )}
            <button className={`btn sm ${audioOpen ? "on" : ""}`} onClick={() => openStudio(audioOpen ? null : "audio")}>
              <AudioLines size={14} /> Звук{settings.audio.enabled ? " · вкл" : ""}
            </button>
            <button className={`btn sm ${filtersOpen ? "on" : ""}`} onClick={() => openStudio(filtersOpen ? null : "picture")}>
              <SlidersHorizontal size={14} /> Изображение{settings.videoFilter.enabled || autoNight ? " ·" : ""}
              {autoNight ? " ночь" : settings.videoFilter.enabled ? " вкл" : ""}
            </button>
          </div>
        )}

        {studio && (
          <section className="glass panel reveal studio">
            <div className="studio-head">
              <Segmented<StudioTab>
                label="Студия"
                value={studio}
                onChange={openStudio}
                options={[
                  { value: "picture", label: <><SlidersHorizontal size={13} /> Изображение</> },
                  { value: "audio", label: <><AudioLines size={13} /> Звук</> },
                  ...(direct ? [{ value: "clip" as const, label: <><Scissors size={13} /> Клип</> }] : []),
                ]}
              />
              <span className="spacer" />
              <button className="nav-btn" aria-label="Закрыть студию" onClick={() => openStudio(null)}>
                <X size={15} />
              </button>
            </div>
            {studio === "clip" && (
            <ClipPanel
              editor={clip}
              frameSrc={preview.data ?? null}
              onOpenEpisode={(id, t) => goTo(id, t)}
              video={videoEl}
              cues={subtitleQ.data ?? []}
              subStyle={settings.subtitles}
              caption={{ title, line: `Серия ${episode.data?.number ?? ""} · ${player ? playerLabel(player) : ""} · ${q ? qualityLabel(q.quality) : ""}` }}
              blurFill={settings.clips.blurFill}
              exporting={clipBusy}
              progress={clipProgress}
              onExport={() => void exportClip()}
              onCancel={() => clipAbort.current?.abort()}
              onClose={() => setClipOn(false)}
              onSeek={(t) => videoEl && (videoEl.currentTime = t)}
              onPreview={() => {
                if (!videoEl) return;
                videoEl.currentTime = clip.state.start;
                void videoEl.play();
                const stop = (): void => {
                  if (videoEl.currentTime >= clip.state.end) {
                    videoEl.pause();
                    videoEl.removeEventListener("timeupdate", stop);
                  }
                };
                videoEl.addEventListener("timeupdate", stop);
              }}
            />
            )}
            {studio === "audio" && <AudioPanel audio={settings.audio} onChange={(a) => void update({ audio: a })} />}
            {studio === "picture" && <FilterPanel filter={settings.videoFilter} autoNightActive={autoNight} onChange={(f) => void update({ videoFilter: f })} />}
          </section>
        )}

        {details.data && episode.data && (
          <section className="glass panel">
            <Segmented<InfoTab>
              label="Раздел"
              value={infoTab}
              onChange={setInfoTab}
              options={[
                { value: "episode", label: `Комментарии к серии ${episode.data.number}` },
                { value: "title", label: "Обсуждение тайтла" },
                { value: "marks", label: `Метки${marks.data?.length ? ` · ${marks.data.length}` : ""}` },
              ]}
            />
            <div style={{ marginTop: 14 }}>
              {infoTab === "episode" && <Comments key={`e${episode.data.id}`} postId={episode.data.id} postType="episodes" emptyText="К этой серии ещё нет комментариев" />}
              {infoTab === "title" && <Comments key={`a${details.data.id}`} postId={details.data.id} postType="anime" />}
              {infoTab === "marks" && (
                <div className="marks">
                  {(marks.data ?? []).length === 0 && <EmptyState icon={Bookmark} title="Меток пока нет — нажмите B в плеере" />}
                  {(marks.data ?? []).map((m) => (
                    <div
                      key={m.id}
                      className="mark-row"
                      onClick={() => goTo(m.episodeId, m.time)}
                      onContextMenu={ctx.handler(() => [
                        { label: "Перейти", icon: "play", run: () => goTo(m.episodeId, m.time) },
                        { label: "Удалить метку", icon: "trash", danger: true, run: async () => { await ipc.checkpointRemove(m.id); await qc.invalidateQueries({ queryKey: ["checkpoints", animeId] }); } },
                      ])}
                    >
                      <Bookmark size={14} />
                      <b>Серия {m.episodeNumber}</b>
                      <span className="mark-time">{formatTime(m.time)}</span>
                      <span className="spacer" />
                      <span className="dim">{new Date(m.createdAt).toLocaleString("ru-RU", { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" })}</span>
                      <button
                        className="nav-btn"
                        aria-label="Удалить метку"
                        onClick={(e) => {
                          e.stopPropagation();
                          void ipc.checkpointRemove(m.id).then(() => qc.invalidateQueries({ queryKey: ["checkpoints", animeId] }));
                        }}
                      >
                        <Trash2 size={13} />
                      </button>
                    </div>
                  ))}
                </div>
              )}
            </div>
          </section>
        )}
      </div>

      {!theater && (
        <aside className="watch-side glass">
          <Segmented<SideTab>
            label="Панель"
            value={sideTab}
            onChange={setSideTab}
            options={[
              { value: "episodes", label: `Серии${sorted.length ? ` · ${sorted.length}` : ""}` },
              { value: "teams", label: `Озвучка · ${players.length}` },
            ]}
          />
          {sideTab === "episodes" && (
            <div className="side-scroll">
              {episodes.isPending && <RowSkeletons count={8} h={54} />}
              {sorted.map((ep) => (
                <EpisodeRow
                  key={ep.id}
                  ep={ep}
                  current={ep.id === episodeId}
                  thumb={thumbs.get(ep.id)}
                  parallaxOn={settings.parallax.enabled && settings.parallax.episodeThumbs}
                  onPick={() => goTo(ep.id)}
                />
              ))}
            </div>
          )}
          {sideTab === "teams" && (
            <div className="side-scroll">
              {voice.length > 0 && <div className="side-group">Озвучка</div>}
              {voice.map((p) => (
                <TeamRow key={p.id} p={p} current={p.id === player?.id} onPick={() => choosePlayer(p)} />
              ))}
              {subs.length > 0 && <div className="side-group">Субтитры</div>}
              {subs.map((p) => (
                <TeamRow key={p.id} p={p} current={p.id === player?.id} onPick={() => choosePlayer(p)} />
              ))}
            </div>
          )}
        </aside>
      )}
    </div>
  );
}
