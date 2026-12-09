/**
 * Picture-in-picture window: a borderless always-on-top mini player. The stream comes from the
 * local proxy (already cached by the main player), so it starts instantly. Shows the subtitle track
 * chosen in the main player with the user's subtitle style, and can be dragged by any point of the
 * picture (a press that moves more than a few pixels starts a window drag; a still click toggles play).
 * @module windows/PipApp
 */
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Pause, Play, Volume2, VolumeX, X } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { formatTime } from "../lib/format";
import { ipc } from "../lib/ipc";
import { parseSubtitles, type Cue, type SubtitleStyle } from "../lib/subtitles";
import { SubtitleOverlay } from "../player/SubtitleOverlay";

/** Parameters encoded in the hash: `#/pip?src=…&t=…&title=…[&sub=…&fmt=…]`. */
export interface PipParams {
  src: string;
  time: number;
  title: string;
  /** Subtitle file URL (empty = none). */
  sub: string;
  /** Subtitle format (`ass` / `vtt`). */
  fmt: string;
}

/** Pointer travel (px) after which a press becomes a window drag. */
export const DRAG_THRESHOLD = 4;

/**
 * Parses PiP parameters from a location hash.
 * @param hash `window.location.hash`.
 * @returns Parameters (empty src when missing).
 */
export function parsePipHash(hash: string): PipParams {
  const q = new URLSearchParams(hash.split("?")[1] ?? "");
  return { src: q.get("src") ?? "", time: Number(q.get("t")) || 0, title: q.get("title") ?? "", sub: q.get("sub") ?? "", fmt: q.get("fmt") ?? "vtt" };
}

/**
 * PiP window root.
 */
export function PipApp(): ReactNode {
  const p = parsePipHash(window.location.hash);
  const v = useRef<HTMLVideoElement | null>(null);
  const [playing, setPlaying] = useState(true);
  const [muted, setMuted] = useState(false);
  const [time, setTime] = useState(p.time);
  const [dur, setDur] = useState(0);
  const [videoEl, setVideoEl] = useState<HTMLVideoElement | null>(null);
  const [cues, setCues] = useState<Cue[]>([]);
  const [subStyle, setSubStyle] = useState<SubtitleStyle | null>(null);
  const press = useRef<{ x: number; y: number; dragging: boolean } | null>(null);

  useEffect(() => {
    document.documentElement.dataset["window"] = "pip";
  }, []);

  // Subtitles: same file and style as in the main player.
  useEffect(() => {
    if (!p.sub) return;
    let alive = true;
    void Promise.all([ipc.subtitleFetch(p.sub), ipc.settingsGet()])
      .then(([text, settings]) => {
        if (!alive) return;
        setCues(parseSubtitles(text, p.fmt));
        setSubStyle(settings.subtitles);
      })
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [p.sub, p.fmt]);

  /** Toggles playback. */
  const toggle = (): void => {
    const el = v.current;
    if (el) void (el.paused ? el.play() : el.pause());
  };

  /** Closes the PiP window. */
  const close = (): void => void getCurrentWindow().close();

  return (
    <div
      className="pip"
      onPointerDown={(e) => {
        if (e.button !== 0 || (e.target as HTMLElement).closest("button, input")) return;
        press.current = { x: e.clientX, y: e.clientY, dragging: false };
      }}
      onPointerMove={(e) => {
        const pr = press.current;
        if (!pr || pr.dragging || Math.hypot(e.clientX - pr.x, e.clientY - pr.y) < DRAG_THRESHOLD) return;
        pr.dragging = true;
        void getCurrentWindow().startDragging();
      }}
      onPointerUp={(e) => {
        const pr = press.current;
        press.current = null;
        if (pr && !pr.dragging && !(e.target as HTMLElement).closest("button, input")) toggle();
      }}
    >
      <video
        ref={(el) => {
          v.current = el;
          setVideoEl(el);
        }}
        src={p.src}
        autoPlay
        playsInline
        crossOrigin="anonymous"
        onLoadedMetadata={(e) => {
          setDur(e.currentTarget.duration);
          if (p.time > 1) e.currentTarget.currentTime = p.time;
        }}
        onTimeUpdate={(e) => setTime(e.currentTarget.currentTime)}
        onPlay={() => setPlaying(true)}
        onPause={() => setPlaying(false)}
        onDoubleClick={close}
      />
      {subStyle && cues.length > 0 && <SubtitleOverlay video={videoEl} cues={cues} style={{ ...subStyle, size: Math.max(subStyle.size, 0.06) }} />}
      <div className="pip-bar">
        <button className="p-btn" aria-label={playing ? "Пауза" : "Играть"} onClick={() => (v.current?.paused ? void v.current.play() : v.current?.pause())}>
          {playing ? <Pause size={16} fill="#fff" /> : <Play size={16} fill="#fff" />}
        </button>
        <button
          className="p-btn"
          aria-label="Звук"
          onClick={() => {
            if (v.current) v.current.muted = !v.current.muted;
            setMuted((m) => !m);
          }}
        >
          {muted ? <VolumeX size={16} /> : <Volume2 size={16} />}
        </button>
        <span className="pip-title">
          {p.title} · {formatTime(time)} / {formatTime(dur)}
        </span>
        <button className="p-btn" aria-label="Закрыть" onClick={close}>
          <X size={16} />
        </button>
      </div>
      <input
        className="pip-seek"
        type="range"
        min={0}
        max={dur || 1}
        step={1}
        value={time}
        aria-label="Перемотка"
        style={{ ["--fill" as string]: `${dur ? (time / dur) * 100 : 0}%` }}
        onChange={(e) => v.current && (v.current.currentTime = Number(e.target.value))}
      />
    </div>
  );
}

/**
 * Dimming overlay window for other monitors ("lights off"): plain black at the given opacity.
 */
export function DimApp(): ReactNode {
  const o = Number(new URLSearchParams(window.location.hash.split("?")[1] ?? "").get("o")) || 0.85;
  useEffect(() => {
    document.documentElement.dataset["window"] = "dim";
  }, []);
  return <div className="dim-screen" style={{ opacity: o }} />;
}
