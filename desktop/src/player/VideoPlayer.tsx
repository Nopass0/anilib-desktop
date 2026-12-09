/**
 * Custom video player.
 *
 * Features: glass auto-hiding controls, seek bar with proxy cache map, ±5/10 s, frame stepping,
 * speed, quality, subtitles (VTT), volume (remembered), skip-opening, PiP, fullscreen, screenshot,
 * next/prev episode with auto-play countdown, resume position, keyboard shortcuts, eye-care video
 * filter and realtime OCR + translation overlay. Iframe players (Kodik) fall back to an embed.
 * @module player/VideoPlayer
 */
import {
  Bookmark, Camera, Captions, Download, Gauge, Languages, Layers, Maximize, Minimize, MoreHorizontal, Pause, PictureInPicture2, Play, RectangleHorizontal,
  AudioLines, Lightbulb, Scissors, LightbulbOff, PictureInPicture, RotateCcw, SkipBack, SkipForward, SlidersHorizontal, Volume1, Volume2, VolumeX,
} from "lucide-react";
import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { Loader } from "../components/Loader";
import { Menu, MenuItem } from "../components/ui";
import { formatTime } from "../lib/format";
import { OpeningDetector, videoSignature, type OpeningMark } from "../lib/opening";
import { ipc, toAppError } from "../lib/ipc";
import { controlsDensity, keyToAction, qualityLabel, SPEEDS, stepSpeed, type PlayerAction } from "../lib/player";
import type { AudioSettings, Subtitle, VideoFilter, VideoQuality } from "../lib/types";
import { AudioEngine } from "./audio";
import { ClipCropOverlay, ClipRangeBar, type ClipEditor } from "./ClipEditor";
import { SubtitleOverlay } from "./SubtitleOverlay";
import type { Cue, SubtitleStyle } from "../lib/subtitles";
import { useContextMenu } from "../state/contextMenu";
import { useGlFilter } from "./useGlFilter";
import { OcrOverlay } from "./OcrOverlay";
import { PausedParallax } from "./PausedParallax";
import { useSakugaEngine } from "./SakugaEngine";
import { useOptionalSettings, useSettings } from "../state/settings";
import { SeekBar } from "./SeekBar";
import { useOcr } from "./useOcr";

/** Props. */
export interface VideoPlayerProps {
  /** Local proxy URL of a direct video (`null` while resolving or for iframe players). */
  streamUrl: string | null;
  /** Iframe URL for external players. */
  iframeUrl: string | null;
  /** Title shown in the top bar. */
  title: string;
  /** Episode line. */
  subtitle: string;
  /** Subtitle tracks of the player. */
  subtitles: Subtitle[];
  /** Quality variants. */
  qualities: VideoQuality[];
  /** Selected quality. */
  quality: number;
  /** Quality change. */
  onQuality: (q: number) => void;
  /** Resume position, s. */
  startAt: number;
  /** Proxy cache spans (0..1). */
  cached: ReadonlyArray<readonly [number, number]>;
  /** Status chip text (e.g. prefetch progress). */
  status?: string | null;
  hasNext: boolean;
  hasPrev: boolean;
  onNext: () => void;
  onPrev: () => void;
  /** Periodic progress callback. */
  onProgress: (position: number, duration: number) => void;
  /** Download current episode. */
  onDownload?: (() => void) | undefined;
  autoplayNext: boolean;
  skipSeconds: number;
  /** GPU picture filter. */
  filter: VideoFilter;
  /** Parsed subtitles of the selected source. */
  subtitleCues?: readonly Cue[] | undefined;
  /** Subtitle style. */
  subtitleStyle?: SubtitleStyle | undefined;
  /** Available subtitle sources. */
  subtitleSources?: ReadonlyArray<{ id: string; label: string }> | undefined;
  /** Selected source id (`null` = off). */
  subtitleSource?: string | null | undefined;
  onSubtitleSource?: ((id: string | null) => void) | undefined;
  /** Nudge subtitle timing (seconds). */
  onSubtitleOffset?: ((delta: number) => void) | undefined;
  /** Exposes the current video element. */
  onVideo?: ((v: HTMLVideoElement | null) => void) | undefined;
  /** Clip editor when clip mode is on. */
  clip?: ClipEditor | null | undefined;
  /** Toggle clip mode. */
  onClipMode?: (() => void) | undefined;
  /** Audio processing. */
  audio?: AudioSettings | undefined;
  /** Sound panel visibility (button state). */
  audioOpen?: boolean | undefined;
  onToggleAudio?: (() => void) | undefined;
  /** Light stream for seek-bar frame previews. */
  previewSrc?: string | null | undefined;
  /** Seek step for arrows and J/L. */
  seekStep?: number | undefined;
  /** Skip the opening automatically (needs a marked opening of the title). */
  autoSkipOpening?: boolean | undefined;
  /** Marked opening of the title (frame fingerprints), if any. */
  opening?: OpeningMark | null | undefined;
  /** Open the always-on-top picture-in-picture window at the given time. */
  onPip?: ((time: number) => void) | undefined;
  /** "Lights off" state and toggle. */
  lightsOff?: boolean | undefined;
  onToggleLights?: (() => void) | undefined;
  /** Reports whether the night preset is applied automatically. */
  onAutoNight?: ((active: boolean) => void) | undefined;
  /** Checkpoint times (s) of this episode. */
  markers?: readonly number[] | undefined;
  /** Save a checkpoint at the given time. */
  onCheckpoint?: ((time: number) => void) | undefined;
  /** Position the episode was automatically resumed from (shows an undo chip). */
  resumedFrom?: number | null | undefined;
  /** Filter panel visibility (button state). */
  filtersOpen?: boolean | undefined;
  onToggleFilters?: (() => void) | undefined;
  /** Theater (wide) mode. */
  theater?: boolean | undefined;
  onToggleTheater?: (() => void) | undefined;
  ocr: { intervalMs: number; maxWidth: number; autoTranslate: boolean };
  /** Name for screenshots. */
  screenshotName: string;
  /** Show a toast. */
  notify: (text: string, kind?: "info" | "success" | "error") => void;
}

/** Remembered volume key. */
const VOLUME_KEY = "anilib.volume";

/**
 * Reads the remembered volume.
 * @returns `[volume 0..1, muted]`.
 */
function loadVolume(): [number, boolean] {
  try {
    const v = JSON.parse(localStorage.getItem(VOLUME_KEY) ?? "null") as { v?: number; m?: boolean } | null;
    return [typeof v?.v === "number" ? v.v : 1, v?.m === true];
  } catch {
    return [1, false];
  }
}

/**
 * Player component.
 * @param props Component props.
 */
export function VideoPlayer(props: VideoPlayerProps): ReactNode {
  const { streamUrl, iframeUrl, qualities, quality, onQuality, startAt, hasNext, onNext, onPrev, hasPrev, onProgress, autoplayNext, skipSeconds, notify } = props;
  const root = useRef<HTMLDivElement | null>(null);
  // Bar density by player width: 0 = all buttons, 1 = extras in "⋯", 2 = also speed/quality in "⋯".
  const [compact, setCompact] = useState<0 | 1 | 2>(0);
  useEffect(() => {
    const el = root.current;
    if (!el) return;
    const ro = new ResizeObserver(([e]) => setCompact(controlsDensity(e?.contentRect.width ?? 1200)));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  const [video, setVideo] = useState<HTMLVideoElement | null>(null);
  const [playing, setPlaying] = useState(false);
  const [waiting, setWaiting] = useState(true);
  const [time, setTime] = useState(0);
  const [duration, setDuration] = useState(0);
  const [buffered, setBuffered] = useState<Array<[number, number]>>([]);
  const [[volume, muted], setVol] = useState<[number, boolean]>(loadVolume);
  const [speed, setSpeed] = useState(1);
  const [fullscreen, setFullscreen] = useState(false);
  const [idle, setIdle] = useState(false);
  const [flash, setFlash] = useState<string | null>(null);
  const [ocrOn, setOcrOn] = useState(false);
  const [countdown, setCountdown] = useState<number | null>(null);
  const idleTimer = useRef(0);
  const flashTimer = useRef(0);
  const lastReport = useRef(0);
  const resumeTime = useRef(startAt);

  const ocr = useOcr(video, { enabled: ocrOn && !!streamUrl, intervalMs: props.ocr.intervalMs, maxWidth: props.ocr.maxWidth, translate: props.ocr.autoTranslate });
  const [glCanvas, setGlCanvas] = useState<HTMLCanvasElement | null>(null);
  const [sakugaCanvas, setSakugaCanvas] = useState<HTMLCanvasElement | null>(null);
  const appSettings = useOptionalSettings();
  const sakugaCtx = (() => {
    try {
      return useSettings();
    } catch {
      return null;
    }
  })();
  const wantSakuga = appSettings.sakuga.enabled && (appSettings.sakuga.interpolation > 0.01 || appSettings.sakuga.upscale > 0.01);
  // Suspend `useGlFilter` whenever Sakuga is active so `<video>` is NEVER uploaded to two WebGL2 contexts at once!
  const gl = useGlFilter(video, glCanvas, wantSakuga ? { ...props.filter, enabled: false, autoNight: false } : props.filter);
  const nightHour = new Date().getHours();
  const sakugaNight = !props.filter.enabled && props.filter.autoNight && (nightHour >= 22 || nightHour < 6);
  const handleAmbientGlow = useCallback((rgb: string | null) => {
    const el = root.current;
    if (!el) return;
    if (rgb) el.style.setProperty("--player-glow", rgb);
    else el.style.removeProperty("--player-glow");
  }, []);
  const sakugaActive = useSakugaEngine(
    video,
    sakugaCanvas,
    appSettings.sakuga,
    playing,
    sakugaNight,
    appSettings.d3Smart,
    handleAmbientGlow,
  );
  const [resumeChip, setResumeChip] = useState<number | null>(null);
  const ctx = useContextMenu();
  const { onAutoNight, resumedFrom } = props;
  useEffect(() => onAutoNight?.(gl.autoNight), [gl.autoNight, onAutoNight]);
  // Audio graph: created once per <video> element, parameters updated live.
  const engine = useRef<AudioEngine | null>(null);
  useEffect(() => {
    if (!video) return;
    try {
      engine.current = new AudioEngine(video);
    } catch {
      engine.current = null;
    }
    return () => {
      engine.current?.close();
      engine.current = null;
    };
  }, [video]);
  useEffect(() => {
    if (props.audio) engine.current?.apply(props.audio);
  }, [props.audio, video]);
  // Show "resumed from …" for a few seconds after auto-resume.
  useEffect(() => {
    if (!resumedFrom || resumedFrom < 5) return;
    setResumeChip(resumedFrom);
    const t = window.setTimeout(() => setResumeChip(null), 9000);
    return () => window.clearTimeout(t);
  }, [resumedFrom, streamUrl]);

  /** Shows a short centred message. */
  const showFlash = useCallback((text: string) => {
    setFlash(text);
    window.clearTimeout(flashTimer.current);
    flashTimer.current = window.setTimeout(() => setFlash(null), 900);
  }, []);

  // Opening auto-skip: fingerprint each decoded frame (~11/s, first 60 % of the episode) and compare
  // with the marked opening; on a confirmed match jump to its end. One detector per episode.
  const opening = props.opening;
  const autoSkip = !!props.autoSkipOpening;
  useEffect(() => {
    if (!video || !opening || !autoSkip) return;
    const det = new OpeningDetector(opening);
    let stop = false;
    let last = 0;
    const onSeeking = (): void => det.reset();
    const schedule = (): void => {
      if (stop) return;
      if ("requestVideoFrameCallback" in video) video.requestVideoFrameCallback(tick);
      else window.setTimeout(tick, 90);
    };
    const tick = (): void => {
      if (stop || det.fired) return;
      const now = performance.now();
      if (now - last >= 85 && !video.paused && video.currentTime < (video.duration || 1e9) * 0.6) {
        last = now;
        const sig = videoSignature(video);
        const to = sig ? det.feed(video.currentTime, sig) : null;
        if (to !== null && to < video.duration - 5 && to > video.currentTime) {
          video.currentTime = to;
          showFlash("Опенинг пропущен");
        }
      }
      schedule();
    };
    video.addEventListener("seeking", onSeeking);
    schedule();
    return () => {
      stop = true;
      video.removeEventListener("seeking", onSeeking);
    };
  }, [video, opening, autoSkip, streamUrl, showFlash]);

  /** Wakes the controls and schedules auto-hide. */
  const poke = useCallback(() => {
    setIdle(false);
    window.clearTimeout(idleTimer.current);
    idleTimer.current = window.setTimeout(() => setIdle(true), 2600);
  }, []);

  // Keep resume position when the source (quality) changes mid-episode.
  useEffect(() => {
    resumeTime.current = startAt;
  }, [startAt]);
  useEffect(() => {
    if (video && video.currentTime > 1) resumeTime.current = video.currentTime;
    setCountdown(null);
    setWaiting(true);
    }, [streamUrl]);

  // Apply volume / speed and remember volume.
  useEffect(() => {
    if (!video) return;
    video.volume = volume;
    video.muted = muted;
    try {
      localStorage.setItem(VOLUME_KEY, JSON.stringify({ v: volume, m: muted }));
    } catch {
      /* storage may be unavailable */
    }
  }, [video, volume, muted]);
  useEffect(() => {
    if (video) video.playbackRate = speed;
  }, [video, speed, streamUrl]);

  const { onVideo } = props;
  useEffect(() => onVideo?.(video), [video, onVideo]);

  // Fullscreen state.
  useEffect(() => {
    const on = (): void => setFullscreen(document.fullscreenElement === root.current);
    document.addEventListener("fullscreenchange", on);
    return () => document.removeEventListener("fullscreenchange", on);
  }, []);

  // Auto-next countdown.
  useEffect(() => {
    if (countdown === null) return;
    if (countdown <= 0) {
      setCountdown(null);
      onNext();
      return;
    }
    const t = window.setTimeout(() => setCountdown((c) => (c === null ? null : c - 1)), 1000);
    return () => window.clearTimeout(t);
  }, [countdown, onNext]);

  /** Toggles play/pause. */
  const togglePlay = useCallback(() => {
    if (!video) return;
    if (video.paused) void video.play().catch(() => undefined);
    else video.pause();
  }, [video]);

  /** Seeks relative to the current position. */
  const seekBy = useCallback(
    (d: number) => {
      if (!video) return;
      video.currentTime = Math.min(Math.max(0, video.currentTime + d), video.duration || Infinity);
      showFlash(`${d > 0 ? "+" : "−"}${Math.abs(d)} с`);
    },
    [video, showFlash],
  );

  /** Enters/leaves fullscreen on the player element. */
  const toggleFullscreen = useCallback(() => {
    if (document.fullscreenElement) void document.exitFullscreen();
    else void root.current?.requestFullscreen();
  }, []);

  /** Saves the current frame as PNG to Pictures/AniLib. */
  const screenshot = useCallback(async () => {
    if (!video || !video.videoWidth) return;
    const c = document.createElement("canvas");
    c.width = video.videoWidth;
    c.height = video.videoHeight;
    c.getContext("2d")?.drawImage(video, 0, 0);
    const blob = await new Promise<Blob | null>((r) => c.toBlob(r, "image/png"));
    if (!blob) return;
    try {
      const path = await ipc.screenshotSave(new Uint8Array(await blob.arrayBuffer()), `${props.screenshotName} ${formatTime(video.currentTime).replace(/:/g, "-")}`);
      notify(`Скриншот сохранён: ${path}`, "success");
    } catch (e) {
      notify(toAppError(e).message, "error");
    }
  }, [video, props.screenshotName, notify]);

  /** Executes a keyboard action. */
  const run = useCallback(
    (a: PlayerAction) => {
      if (!video && a !== "next" && a !== "prev") return;
      switch (a) {
        case "togglePlay": return togglePlay();
        case "back10": return seekBy(-(props.seekStep ?? 10));
        case "fwd10": return seekBy(props.seekStep ?? 10);
        case "back5": return seekBy(-5);
        case "fwd5": return seekBy(5);
        case "volUp": setVol(([v]) => [Math.min(1, v + 0.05), false]); return showFlash(`Громкость ${Math.round(Math.min(1, volume + 0.05) * 100)}%`);
        case "volDown": setVol(([v]) => [Math.max(0, v - 0.05), false]); return showFlash(`Громкость ${Math.round(Math.max(0, volume - 0.05) * 100)}%`);
        case "mute": return setVol(([v, m]) => [v, !m]);
        case "fullscreen": return toggleFullscreen();
        case "next": return hasNext ? onNext() : undefined;
        case "prev": return hasPrev ? onPrev() : undefined;
        case "skip": return seekBy(skipSeconds);
        case "ocr": setOcrOn((o) => !o); return showFlash(ocrOn ? "Распознавание выкл." : "Распознавание и перевод");
        case "screenshot": return void screenshot();
        case "slower": { const s = stepSpeed(speed, -1); setSpeed(s); return showFlash(`Скорость ${s}×`); }
        case "faster": { const s = stepSpeed(speed, 1); setSpeed(s); return showFlash(`Скорость ${s}×`); }
        case "frameBack": video?.pause(); if (video) video.currentTime = Math.max(0, video.currentTime - 1 / 24); return;
        case "frameFwd": video?.pause(); if (video) video.currentTime += 1 / 24; return;
        case "pip":
          if (props.onPip && video) {
            video.pause();
            return props.onPip(video.currentTime);
          }
          return void (document.pictureInPictureElement ? document.exitPictureInPicture() : video?.requestPictureInPicture())?.catch(() => undefined);
        case "checkpoint": if (video && props.onCheckpoint) { props.onCheckpoint(video.currentTime); showFlash(`Метка ${formatTime(video.currentTime)}`); } return;
        case "theater": return props.onToggleTheater?.();
        case "lights": return props.onToggleLights?.();
        case "clip": return props.onClipMode?.();
        case "clipStart": if (props.clip && video) { props.clip.setStart(video.currentTime); showFlash(`Начало клипа ${formatTime(video.currentTime)}`); } return;
        case "clipEnd": if (props.clip && video) { props.clip.setEnd(video.currentTime); showFlash(`Конец клипа ${formatTime(video.currentTime)}`); } return;
        case "clipAdd": if (props.clip && video) { props.clip.addSegment(video.currentTime); showFlash(`Новый фрагмент с ${formatTime(video.currentTime)}`); } return;
        case "clipKey": if (props.clip && video) { props.clip.addKey(video.currentTime); showFlash("Ключевой кадр"); } return;
        case "subs": {
          const list = props.subtitleSources ?? [];
          if (!list.length) return;
          const next = props.subtitleSource ? null : (list[0]?.id ?? null);
          props.onSubtitleSource?.(next);
          return showFlash(next ? "Субтитры включены" : "Субтитры выключены");
        }
      }
    },
    [video, togglePlay, seekBy, toggleFullscreen, hasNext, hasPrev, onNext, onPrev, skipSeconds, ocrOn, screenshot, speed, volume, showFlash, props],
  );

  // Global keyboard shortcuts (ignored while typing).
  useEffect(() => {
    const onKey = (e: KeyboardEvent): void => {
      const tag = (e.target as HTMLElement | null)?.tagName;
      const a = keyToAction({ key: e.key, ctrlKey: e.ctrlKey, metaKey: e.metaKey, altKey: e.altKey, shiftKey: e.shiftKey, targetIsInput: tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" });
      if (!a) return;
      e.preventDefault();
      poke();
      run(a);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [run, poke]);

  const VolumeIcon = muted || volume === 0 ? VolumeX : volume < 0.5 ? Volume1 : Volume2;

  if (!streamUrl && iframeUrl) {
    return (
      <div className="player">
        <iframe src={iframeUrl} allow="autoplay; fullscreen; picture-in-picture" allowFullScreen title={props.title} />
      </div>
    );
  }

  // Secondary actions shown as buttons or folded into the "⋯" menu (see `compact`).
  const extras: { key: string; label: string; icon: ReactNode; on?: boolean; run: () => void }[] = [
    ...(props.onCheckpoint ? [{ key: "mark", label: "Поставить метку (B)", icon: <Bookmark size={17} />, run: () => run("checkpoint") }] : []),
    ...(props.onToggleAudio ? [{ key: "audio", label: "Звук и эквалайзер", icon: <AudioLines size={17} />, on: !!props.audioOpen, run: props.onToggleAudio }] : []),
    ...(props.onToggleFilters ? [{ key: "picture", label: "Изображение", icon: <SlidersHorizontal size={17} />, on: !!props.filtersOpen, run: props.onToggleFilters }] : []),
    ...(sakugaCtx
      ? [
          {
            key: "sakuga",
            label: "Сакуга-движок: интерполяция + FSR (эксп.)",
            icon: <Gauge size={17} />,
            on: appSettings.sakuga.enabled,
            run: () => {
              const next = !appSettings.sakuga.enabled;
              void sakugaCtx.update({ sakuga: { ...appSettings.sakuga, enabled: next } });
              showFlash(next ? "Сакуга-движок вкл." : "Сакуга-движок выкл.");
            },
          },
          {
            key: "paused3d",
            label: "3D-параллакс серии на паузе",
            icon: <Layers size={17} />,
            on: appSettings.parallax.enabled && appSettings.parallax.pausedVideo,
            run: () => {
              const next = !(appSettings.parallax.enabled && appSettings.parallax.pausedVideo);
              void sakugaCtx.update({ parallax: { ...appSettings.parallax, enabled: appSettings.parallax.enabled || next, pausedVideo: next } });
              showFlash(next ? "3D на паузе вкл." : "3D на паузе выкл.");
            },
          },
        ]
      : []),
    { key: "ocr", label: "Перевод надписей (T)", icon: <Languages size={18} />, on: ocrOn, run: () => run("ocr") },
    ...(props.onClipMode ? [{ key: "clip", label: "Клип / монтаж (X)", icon: <Scissors size={17} />, on: !!props.clip, run: props.onClipMode }] : []),
    ...(props.onDownload ? [{ key: "dl", label: "Скачать серию", icon: <Download size={18} />, run: props.onDownload }] : []),
    { key: "shot", label: "Скриншот (C)", icon: <Camera size={18} />, run: () => void screenshot() },
    ...(props.onToggleLights ? [{ key: "lights", label: "Выключить свет (\\)", icon: props.lightsOff ? <LightbulbOff size={17} /> : <Lightbulb size={17} />, on: !!props.lightsOff, run: props.onToggleLights }] : []),
    {
      key: "pip",
      label: "Картинка в картинке (I)",
      icon: props.onPip ? <PictureInPicture size={18} /> : <PictureInPicture2 size={18} />,
      run: () => {
        if (props.onPip && video) {
          video.pause();
          props.onPip(video.currentTime);
        } else run("pip");
      },
    },
    ...(props.onToggleTheater ? [{ key: "theater", label: "Режим кинотеатра (W)", icon: <RectangleHorizontal size={17} />, on: !!props.theater, run: props.onToggleTheater }] : []),
  ];

  return (
    <div
      ref={root}
      className={`player ${idle && playing && !props.clip ? "idle" : ""} ${gl.active || sakugaActive ? "filtered" : ""} ${sakugaActive ? "sakuga-on" : ""} ${appSettings.d3Smart?.ambilight && sakugaActive ? "ambilight" : ""} ${props.clip ? "clip-mode" : ""}`}
      onContextMenu={ctx.handler(() => [
        { label: playing ? "Пауза" : "Воспроизвести", icon: playing ? "pause" : "play", hint: "Пробел", run: togglePlay },
        { label: "Метка на этом моменте", icon: "bookmark", hint: "B", disabled: !props.onCheckpoint, run: () => run("checkpoint") },
        { label: "Скриншот кадра", icon: "camera", hint: "C", run: () => void screenshot() },
        { label: "Распознать и перевести надписи", icon: "text", hint: "T", run: () => run("ocr") },
        "sep",
        { label: `Копировать время ${formatTime(time)}`, icon: "clock", run: () => ctx.copy(formatTime(time)) },
        ...(props.onDownload ? [{ label: "Скачать серию", icon: "download" as const, run: props.onDownload }] : []),
      ])}
      onMouseMove={poke}
      onMouseLeave={() => playing && setIdle(true)}
      onDoubleClick={toggleFullscreen}
    >
      {streamUrl && (
        <video
          key={streamUrl}
          ref={setVideo}
          src={streamUrl}
          crossOrigin="anonymous"
          autoPlay
          playsInline
          preload="auto"
          onClick={togglePlay}
          onLoadedMetadata={(e) => {
            const v = e.currentTarget;
            setDuration(v.duration);
            if (resumeTime.current > 1 && resumeTime.current < v.duration - 5) v.currentTime = resumeTime.current;
          }}
          onPlay={() => setPlaying(true)}
          onPause={() => {
            setPlaying(false);
            setIdle(false);
            const v = video;
            if (v) onProgress(v.currentTime, v.duration);
          }}
          onWaiting={() => setWaiting(true)}
          onPlaying={() => setWaiting(false)}
          onCanPlay={() => setWaiting(false)}
          onTimeUpdate={(e) => {
            const v = e.currentTarget;
            setTime(v.currentTime);
            if (Date.now() - lastReport.current > 5000) {
              lastReport.current = Date.now();
              onProgress(v.currentTime, v.duration);
            }
          }}
          onProgress={(e) => {
            const b = e.currentTarget.buffered;
            setBuffered(Array.from({ length: b.length }, (_, i) => [b.start(i), b.end(i)] as [number, number]));
          }}
          onEnded={(e) => {
            onProgress(e.currentTarget.duration, e.currentTarget.duration);
            if (autoplayNext && hasNext) setCountdown(5);
          }}
          onError={() => notify("Не удалось воспроизвести видео. Попробуйте другое качество или озвучку.", "error")}
        >
        </video>
      )}
      <canvas ref={setGlCanvas} className="p-gl" aria-hidden />
      <canvas ref={setSakugaCanvas} className="p-sakuga" aria-hidden />
      <PausedParallax video={video} playing={playing} waiting={waiting} />

      {props.subtitleCues && props.subtitleStyle && props.subtitleSource ? <SubtitleOverlay video={video} cues={props.subtitleCues} style={props.subtitleStyle} /> : null}
      {props.clip && <ClipCropOverlay video={video} editor={props.clip} />}
      {ocrOn && <OcrOverlay video={video} blocks={ocr.blocks} translations={ocr.translations} showOriginal={!props.ocr.autoTranslate} />}
      {(waiting || !streamUrl) && (
        <div className="p-loading">
          <Loader size={56} label="Буферизация" />
        </div>
      )}
      {flash && <div className="p-flash">{flash}</div>}

      <div className="p-overlay">
        <div className="p-top">
          <div style={{ minWidth: 0 }}>
            <div style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>{props.title}</div>
            <div style={{ fontSize: 12, opacity: 0.8, fontWeight: 500 }}>{props.subtitle}</div>
          </div>
          <span className="spacer" />
          {resumeChip !== null && (
            <span className="p-chip">
              Продолжено с {formatTime(resumeChip)}
              <button
                className="chip-btn"
                onClick={() => {
                  if (video) video.currentTime = 0;
                  setResumeChip(null);
                }}
              >
                <RotateCcw size={11} /> С начала
              </button>
            </span>
          )}
          {gl.autoNight && <span className="p-chip">Ночной режим</span>}
          {sakugaActive && <span className="p-chip">Сакуга · FSR</span>}
          {props.status && <span className="p-chip">{props.status}</span>}
          {ocrOn && (
            <span className="p-chip" title={ocr.translateError ?? ""}>
              <Languages size={13} />
              {ocr.error ? `OCR: ${ocr.error}` : `OCR ${ocr.elapsedMs} мс${ocr.translateError ? " · перевод недоступен" : ""}`}
            </span>
          )}
        </div>
        <div className="p-center" onClick={togglePlay}>
          {!playing && !waiting && (
            <button className="p-big" aria-label="Воспроизвести" onClick={(e) => (e.stopPropagation(), togglePlay())}>
              <Play size={34} fill="#fff" />
            </button>
          )}
        </div>
        <div className="p-bottom" onClick={(e) => e.stopPropagation()}>
          {props.clip && <ClipRangeBar duration={duration} time={time} editor={props.clip} frameSrc={props.previewSrc} onSeek={(t) => video && (video.currentTime = t)} />}
          <SeekBar current={time} duration={duration} buffered={buffered} cached={props.cached} markers={props.markers ?? []} previewSrc={props.previewSrc ?? null} onSeek={(t) => video && (video.currentTime = t)} />
          <div className="p-controls">
            <button className="p-btn" aria-label="Предыдущая серия" disabled={!hasPrev} onClick={onPrev} style={{ opacity: hasPrev ? 1 : 0.35 }}>
              <SkipBack size={18} />
            </button>
            <button className="p-btn" aria-label={playing ? "Пауза" : "Воспроизвести"} onClick={togglePlay}>
              {playing ? <Pause size={20} fill="#fff" /> : <Play size={20} fill="#fff" />}
            </button>
            <button className="p-btn" aria-label="Следующая серия" disabled={!hasNext} onClick={onNext} style={{ opacity: hasNext ? 1 : 0.35 }}>
              <SkipForward size={18} />
            </button>
            <div className="p-vol-wrap">
              <button className="p-btn" aria-label={muted ? "Включить звук" : "Выключить звук"} onClick={() => setVol(([v, m]) => [v, !m])}>
                <VolumeIcon size={19} />
              </button>
              <input className="p-volume" type="range" min={0} max={1} step={0.01} aria-label="Громкость" value={muted ? 0 : volume} style={{ ["--fill" as string]: `${(muted ? 0 : volume) * 100}%` }} onChange={(e) => setVol([Number(e.target.value), false])} />
            </div>
            <span className="p-time">
              {formatTime(time)} / {formatTime(duration)}
            </span>
            <span className="spacer" />
            {/* Secondary actions: icon buttons on wide players, a "⋯" menu on narrow ones. */}
            {compact === 0 ? (
              extras.map((x) => (
                <button key={x.key} className={`p-btn ${x.on ? "on" : ""}`} aria-label={x.label} title={x.label} onClick={x.run}>
                  {x.icon}
                </button>
              ))
            ) : (
              <Menu
                placement="up"
                align="right"
                trigger={(toggle, open) => (
                  <button className={`p-btn ${open ? "on" : ""}`} aria-label="Ещё" title="Ещё" onClick={toggle}>
                    <MoreHorizontal size={18} />
                  </button>
                )}
              >
                {(close) => (
                  <>
                    {extras.map((x) => (
                      <MenuItem key={x.key} checked={x.on} onClick={() => (close(), x.run())}>
                        <span className="row" style={{ gap: 8 }}>
                          {x.icon} {x.label}
                        </span>
                      </MenuItem>
                    ))}
                    {compact === 2 && (
                      <>
                        <div className="menu-sep" />
                        <div className="menu-label">Скорость</div>
                        <div className="menu-chips">
                          {SPEEDS.map((sp) => (
                            <button key={sp} className={`chip ${sp === speed ? "on" : ""}`} onClick={() => setSpeed(sp)}>
                              {sp}×
                            </button>
                          ))}
                        </div>
                        {qualities.length > 0 && (
                          <>
                            <div className="menu-label">Качество</div>
                            <div className="menu-chips">
                              {[...qualities].sort((x, y) => y.quality - x.quality).map((q) => (
                                <button key={q.quality} className={`chip ${q.quality === quality ? "on" : ""}`} onClick={() => (onQuality(q.quality), close())}>
                                  {qualityLabel(q.quality)}
                                </button>
                              ))}
                            </div>
                          </>
                        )}
                      </>
                    )}
                  </>
                )}
              </Menu>
            )}
            {(props.subtitleSources?.length ?? 0) > 0 && (
              <Menu
                placement="up"
                align="right"
                trigger={(toggle) => (
                  <button className={`p-btn ${props.subtitleSource ? "on" : ""}`} aria-label="Субтитры" title="Субтитры (V)" onClick={toggle}>
                    <Captions size={18} />
                  </button>
                )}
              >
                {(close) => (
                  <>
                    <div className="menu-label">Субтитры</div>
                    <MenuItem checked={!props.subtitleSource} onClick={() => (props.onSubtitleSource?.(null), close())}>
                      Выключены
                    </MenuItem>
                    {props.subtitleSources?.map((s) => (
                      <MenuItem key={s.id} checked={props.subtitleSource === s.id} onClick={() => (props.onSubtitleSource?.(s.id), close())}>
                        {s.label}
                      </MenuItem>
                    ))}
                    <div className="menu-sep" />
                    <div className="menu-label">Синхронизация · {(props.subtitleStyle?.offset ?? 0).toFixed(2)} с</div>
                    <div className="row" style={{ padding: "2px 6px 6px" }}>
                      <button className="btn sm" onClick={() => props.onSubtitleOffset?.(-0.25)}>−0.25 с</button>
                      <button className="btn sm" onClick={() => props.onSubtitleOffset?.(0.25)}>+0.25 с</button>
                    </div>
                  </>
                )}
              </Menu>
            )}
            {compact < 2 && (
              <>
            <Menu
              placement="up"
              align="right"
              trigger={(toggle) => (
                <button className="p-btn text" aria-label="Скорость" onClick={toggle}>
                  <Gauge size={16} /> {speed}×
                </button>
              )}
            >
              {(close) => SPEEDS.map((s) => <MenuItem key={s} checked={s === speed} onClick={() => (setSpeed(s), close())}>{s}×</MenuItem>)}
            </Menu>
            {qualities.length > 0 && (
              <Menu
                placement="up"
                align="right"
                trigger={(toggle) => (
                  <button className="p-btn text" aria-label="Качество" onClick={toggle}>
                    {qualityLabel(quality)}
                  </button>
                )}
              >
                {(close) =>
                  [...qualities].sort((a, b) => b.quality - a.quality).map((q) => (
                    <MenuItem key={q.quality} checked={q.quality === quality} onClick={() => (onQuality(q.quality), close())}>
                      {qualityLabel(q.quality)} {q.quality >= 2000 ? "· Ultra HD" : q.quality >= 1000 ? "· Full HD" : ""}
                    </MenuItem>
                  ))
                }
              </Menu>
            )}
              </>
            )}
            <button className="p-btn" aria-label={fullscreen ? "Выйти из полноэкранного режима" : "Полный экран"} onClick={toggleFullscreen}>
              {fullscreen ? <Minimize size={18} /> : <Maximize size={18} />}
            </button>
          </div>
        </div>
      </div>

      {countdown !== null && (
        <div className="p-next">
          <div style={{ fontWeight: 600 }}>Следующая серия через {countdown} с</div>
          <div className="progress">
            <i style={{ width: `${((5 - countdown) / 5) * 100}%` }} />
          </div>
          <div className="row" style={{ marginTop: 10 }}>
            <button className="btn sm primary" onClick={() => (setCountdown(null), onNext())}>
              Смотреть
            </button>
            <button className="btn sm ghost" style={{ color: "#fff" }} onClick={() => setCountdown(null)}>
              Отмена
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
