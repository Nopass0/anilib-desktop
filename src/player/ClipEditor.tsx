/**
 * Clip editor (vertical shorts / reels):
 * - {@link useClipEditor}: range, crop keyframes, options;
 * - {@link ClipCropOverlay}: draggable 9:16 frame over the player (wheel = zoom); moving it sets a
 *   keyframe at the current moment, playback shows the eased camera path;
 * - {@link ClipRangeBar}: start/end handles and keyframe diamonds over the timeline;
 * - {@link ClipPanel}: live vertical preview, keyframes, options and export.
 * @module player/ClipEditor
 */
import { AlignCenterVertical, AlignEndVertical, AlignStartVertical, ChevronLeft, ChevronRight, Clapperboard, Diamond, Download, Film, Flag, FlagOff, Loader2, Play, Plus, Settings2, Sparkles, Trash2, Type, ZoomIn, ZoomOut } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState, type PointerEvent as RPointerEvent, type ReactNode, type WheelEvent } from "react";
import { centerFromLeft, CLIP_SIZES, cropAt, cropRect, montageLength, moveSegment, normalizeRange, outputSize, upsertKey, type ClipSegment, type Crop, type CropKey, type Transition } from "../lib/clip";
import { drawClipFrame, type RenderJob } from "../lib/clipRender";
import { formatTime } from "../lib/format";
import { containBox } from "../lib/ocrLayout";
import type { ClipSettings } from "../lib/types";
import type { Cue, SubtitleStyle } from "../lib/subtitles";
import { Segmented, Switch } from "../components/ui";
import { useFilmstrip } from "./useFilmstrip";

/** Options shared by the whole clip. */
export interface ClipOptions {
  caption: string;
  subtitles: boolean;
  karaoke: boolean;
  watermark: boolean;
  /** Fade in/out of the whole clip. */
  transition: string;
  height: number;
  fps: number;
}

/** Editor state: options + fragments; `start/end/keys/crop` mirror the active fragment. */
export interface ClipEditorState extends ClipOptions {
  start: number;
  end: number;
  keys: CropKey[];
  /** Crop used when there are no keyframes. */
  crop: Crop;
  /** Montage fragments in playback order (at least one). */
  segments: ClipSegment[];
  /** Index of the fragment being edited. */
  active: number;
  /** Episode open in the player. */
  episodeId: number;
  /** Whether the active fragment is from the open episode (otherwise it cannot be edited here). */
  activeLocal: boolean;
}

/** Editor API. */
export interface ClipEditor {
  state: ClipEditorState;
  /** Patches options and/or the active fragment. */
  set: (patch: Partial<ClipOptions & Pick<ClipSegment, "start" | "end" | "keys" | "crop">>) => void;
  setStart: (t: number) => void;
  setEnd: (t: number) => void;
  /** Crop at a time (keys or static crop of the active fragment). */
  cropAt: (t: number) => Crop;
  /** Moves the crop at time `t` (creates/updates a keyframe when keys exist or `asKey`). */
  moveCrop: (t: number, crop: Crop, asKey: boolean) => void;
  addKey: (t: number) => void;
  removeKey: (t: number) => void;
  reset: (around: number) => void;
  /** Adds a fragment around `t` after the active one and makes it active. */
  addSegment: (t: number) => void;
  /** Makes fragment `i` active. */
  select: (i: number) => void;
  /** Removes fragment `i` (the last one cannot be removed). */
  removeSegment: (i: number) => void;
  /** Moves fragment `i` left/right. */
  moveSegment: (i: number, dir: -1 | 1) => void;
  /** Sets the join transition into fragment `i`. */
  setJoin: (i: number, join: Transition) => void;
  /** Makes a fragment of the open episode active, appending one around `t` when there is none. */
  ensureLocal: (t: number) => void;
}

/** Internal state of the hook. */
interface Inner {
  opts: ClipOptions;
  segments: ClipSegment[];
  active: number;
}

let segId = 1;

/** Episode currently open in the player (fragments remember it). */
export interface EditorEpisode {
  id: number;
  number: string;
  /** Subtitles currently shown (burned into fragments of this episode). */
  cues: readonly Cue[];
}

/** Placeholder when no episode is known (tests). */
const NO_EPISODE: EditorEpisode = { id: 0, number: "", cues: [] };

/**
 * Whether a fragment belongs to the episode open in the player.
 * @param seg Fragment.
 * @param episodeId Current episode.
 */
export function isLocalSegment(seg: Pick<ClipSegment, "episodeId">, episodeId: number): boolean {
  return !seg.episodeId || !episodeId || seg.episodeId === episodeId;
}

/**
 * Editor state hook.
 * @param duration Episode duration.
 * @param defaults Clip settings from preferences.
 * @param initialTime Time to centre the first range on.
 */
export function useClipEditor(duration: number, defaults: ClipSettings, initialTime: number, episode: EditorEpisode = NO_EPISODE): ClipEditor {
  const segAround = useCallback(
    (around: number, len = 30): ClipSegment => {
      const [s, e] = normalizeRange(Math.max(0, around - 3), around + len - 3, duration);
      return { id: segId++, start: s, end: e, keys: [], crop: { x: 0.5, y: 0.5, zoom: 1 }, join: "fade", episodeId: episode.id, episodeNumber: episode.number, cues: episode.cues };
    },
    [duration, episode.id, episode.number, episode.cues],
  );
  const make = useCallback(
    (around: number): Inner => ({
      opts: { caption: "", subtitles: defaults.subtitles, karaoke: true, watermark: defaults.watermark, transition: defaults.transition, height: defaults.height, fps: defaults.fps },
      segments: [segAround(around)],
      active: 0,
    }),
    [segAround, defaults.subtitles, defaults.watermark, defaults.transition, defaults.height, defaults.fps],
  );
  const [inner, setInner] = useState<Inner>(() => make(initialTime));
  // Subtitle track changed in the player: refresh the snapshot of this episode's fragments.
  useEffect(() => {
    setInner((st) => ({ ...st, segments: st.segments.map((x) => (isLocalSegment(x, episode.id) ? { ...x, cues: episode.cues, episodeId: x.episodeId || episode.id, episodeNumber: x.episodeNumber || episode.number } : x)) }));
  }, [episode.id, episode.number, episode.cues]);
  /** Applies `f` to the active fragment. */
  const patchActive = useCallback((f: (seg: ClipSegment) => ClipSegment) => {
    setInner((st) => ({ ...st, segments: st.segments.map((x, i) => (i === st.active ? f(x) : x)) }));
  }, []);

  return useMemo<ClipEditor>(() => {
    const act = inner.segments[inner.active] ?? inner.segments[0] ?? segAround(0);
    const state: ClipEditorState = { ...inner.opts, start: act.start, end: act.end, keys: act.keys, crop: act.crop, segments: inner.segments, active: inner.active, episodeId: episode.id, activeLocal: isLocalSegment(act, episode.id) };
    return {
      state,
      set: (patch) => {
        const { start, end, keys, crop, ...opts } = patch;
        if (Object.keys(opts).length) setInner((st) => ({ ...st, opts: { ...st.opts, ...opts } }));
        if (start !== undefined || end !== undefined || keys !== undefined || crop !== undefined)
          patchActive((x) => ({ ...x, ...(start !== undefined && { start }), ...(end !== undefined && { end }), ...(keys !== undefined && { keys }), ...(crop !== undefined && { crop }) }));
      },
      setStart: (t) =>
        patchActive((x) => {
          const [a, b] = normalizeRange(t, Math.max(t + 1, x.end), duration);
          return { ...x, start: a, end: b };
        }),
      setEnd: (t) =>
        patchActive((x) => {
          const [a, b] = normalizeRange(Math.min(x.start, t - 1), t, duration);
          return { ...x, start: a, end: b };
        }),
      cropAt: (t) => cropAt(act.keys, t, act.crop),
      moveCrop: (t, crop, asKey) => patchActive((x) => (x.keys.length || asKey ? { ...x, keys: upsertKey(x.keys, { t, ...crop }) } : { ...x, crop })),
      addKey: (t) => patchActive((x) => ({ ...x, keys: upsertKey(x.keys, { t, ...cropAt(x.keys, t, x.crop) }) })),
      removeKey: (t) => patchActive((x) => ({ ...x, keys: x.keys.filter((k) => Math.abs(k.t - t) > 0.01) })),
      reset: (around) => setInner(make(around)),
      addSegment: (t) =>
        setInner((st) => {
          const cur = st.segments[st.active];
          // New fragment keeps the crop of the current one (same framing), 10 s long by default.
          const seg = { ...segAround(t, 10), crop: cur ? cropAt(cur.keys, t, cur.crop) : { x: 0.5, y: 0.5, zoom: 1 } };
          const segments = [...st.segments.slice(0, st.active + 1), seg, ...st.segments.slice(st.active + 1)];
          return { ...st, segments, active: st.active + 1 };
        }),
      select: (i) => setInner((st) => ({ ...st, active: Math.min(st.segments.length - 1, Math.max(0, i)) })),
      removeSegment: (i) =>
        setInner((st) => {
          if (st.segments.length <= 1) return st;
          const segments = st.segments.filter((_, j) => j !== i);
          return { ...st, segments, active: Math.min(segments.length - 1, st.active > i ? st.active - 1 : st.active) };
        }),
      moveSegment: (i, dir) =>
        setInner((st) => {
          const segments = moveSegment(st.segments, i, dir);
          const active = st.active === i ? Math.min(segments.length - 1, Math.max(0, i + dir)) : st.active === i + dir ? i : st.active;
          return { ...st, segments, active };
        }),
      setJoin: (i, join) => setInner((st) => ({ ...st, segments: st.segments.map((x, j) => (j === i ? { ...x, join } : x)) })),
      ensureLocal: (t) =>
        setInner((st) => {
          const cur = st.segments[st.active];
          if (cur && isLocalSegment(cur, episode.id)) return st;
          const i = st.segments.findIndex((x) => isLocalSegment(x, episode.id));
          if (i >= 0) return { ...st, active: i };
          return { ...st, segments: [...st.segments, segAround(t, 10)], active: st.segments.length };
        }),
    };
  }, [inner, duration, make, segAround, patchActive, episode.id]);
}

/**
 * Draggable 9:16 frame over the player picture. Outside of the frame is dimmed.
 * @param props.video Player video element.
 * @param props.editor Editor.
 */
export function ClipCropOverlay({ video, editor }: { video: HTMLVideoElement | null; editor: ClipEditor }): ReactNode {
  const [t, setT] = useState(0);
  const [box, setBox] = useState({ left: 0, top: 0, width: 0, height: 0 });
  const drag = useRef<{ x0: number; y0: number; left0: number; top0: number } | null>(null);

  useEffect(() => {
    if (!video) return;
    let raf = 0;
    const loop = (): void => {
      raf = requestAnimationFrame(loop);
      setT(video.currentTime);
    };
    loop();
    const measure = (): void => setBox(containBox(video.clientWidth, video.clientHeight, video.videoWidth, video.videoHeight));
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(video);
    return () => {
      cancelAnimationFrame(raf);
      ro.disconnect();
    };
  }, [video]);

  if (!video || !box.width || !video.videoWidth || !editor.state.activeLocal) return null;
  const sw = video.videoWidth;
  const sh = video.videoHeight;
  const crop = editor.cropAt(t);
  const r = cropRect(sw, sh, crop);
  const k = box.width / sw;
  const rect = { left: box.left + r.x * k, top: box.top + r.y * k, width: r.w * k, height: r.h * k };
  const inRange = t >= editor.state.start - 0.05 && t <= editor.state.end + 0.05;

  /** Starts dragging the frame. */
  const onDown = (e: RPointerEvent<HTMLDivElement>): void => {
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { x0: e.clientX, y0: e.clientY, left0: r.x, top0: r.y };
  };
  /** Moves the frame (source pixel space). */
  const onMove = (e: RPointerEvent<HTMLDivElement>): void => {
    const d = drag.current;
    if (!d) return;
    const left = d.left0 + (e.clientX - d.x0) / k;
    const top = d.top0 + (e.clientY - d.y0) / k;
    const y = crop.zoom > 1 ? Math.min(1, Math.max(0, (top + r.h / 2) / sh)) : crop.y;
    editor.moveCrop(video.currentTime, { ...crop, x: centerFromLeft(left, r.w, sw), y }, false);
  };
  /** Wheel zooms the frame. */
  const onWheel = (e: WheelEvent<HTMLDivElement>): void => {
    e.stopPropagation();
    const zoom = Math.min(3, Math.max(1, crop.zoom * (e.deltaY < 0 ? 1.08 : 1 / 1.08)));
    editor.moveCrop(video.currentTime, { ...crop, zoom }, false);
  };

  /** Moves/zooms the frame at the current moment (keyframe when the fragment already has keys). */
  const place = (patch: Partial<Crop>): void => editor.moveCrop(video.currentTime, { ...crop, ...patch }, false);
  /** Click on the dimmed area: centre the frame on the click point and start dragging from there. */
  const onShade = (e: RPointerEvent<HTMLDivElement>): void => {
    e.stopPropagation();
    const host = e.currentTarget.getBoundingClientRect();
    const sx = (e.clientX - host.left) / k;
    const sy = (e.clientY - host.top) / k;
    place({ x: Math.min(1, Math.max(0, sx / sw)), ...(crop.zoom > 1 ? { y: Math.min(1, Math.max(0, sy / sh)) } : {}) });
  };

  return (
    <div className="clip-overlay" onClick={(e) => e.stopPropagation()} onDoubleClick={(e) => e.stopPropagation()}>
      {/* Dimmed area outside the frame: a click moves the frame there. */}
      <div className="clip-shade-hit" style={{ left: box.left, top: box.top, width: box.width, height: box.height }} onPointerDown={onShade} title="Щёлкните, чтобы перенести рамку сюда" />
      <div className="clip-shade" style={{ left: box.left, top: box.top, width: rect.left - box.left, height: box.height }} />
      <div className="clip-shade" style={{ left: rect.left + rect.width, top: box.top, width: box.left + box.width - rect.left - rect.width, height: box.height }} />
      <div className="clip-shade" style={{ left: rect.left, top: box.top, width: rect.width, height: rect.top - box.top }} />
      <div className="clip-shade" style={{ left: rect.left, top: rect.top + rect.height, width: rect.width, height: box.top + box.height - rect.top - rect.height }} />
      <div
        className={`clip-frame ${inRange ? "" : "out"}`}
        style={rect}
        onPointerDown={onDown}
        onPointerMove={onMove}
        onPointerUp={() => (drag.current = null)}
        onWheel={onWheel}
        title="Перетащите рамку · колесо — зум"
      >
        <i className="grid-v" />
        <i className="grid-h" />
        <div className="clip-frame-bar" onPointerDown={(e) => e.stopPropagation()}>
          <button className="cfb" aria-label="Рамка слева" title="К левому краю" onClick={() => place({ x: 0 })}>
            <AlignStartVertical size={13} />
          </button>
          <button className="cfb" aria-label="Рамка по центру" title="По центру" onClick={() => place({ x: 0.5, y: 0.5 })}>
            <AlignCenterVertical size={13} />
          </button>
          <button className="cfb" aria-label="Рамка справа" title="К правому краю" onClick={() => place({ x: 1 })}>
            <AlignEndVertical size={13} />
          </button>
          <i className="cfb-sep" />
          <button className="cfb" aria-label="Отдалить" title="Отдалить" onClick={() => place({ zoom: Math.max(1, crop.zoom / 1.15) })}>
            <ZoomOut size={13} />
          </button>
          <span className="cfb-zoom">×{crop.zoom.toFixed(1)}</span>
          <button className="cfb" aria-label="Приблизить" title="Приблизить" onClick={() => place({ zoom: Math.min(3, crop.zoom * 1.15) })}>
            <ZoomIn size={13} />
          </button>
          <i className="cfb-sep" />
          <button className="cfb" aria-label="Ключевой кадр" title="Ключевой кадр здесь (G) — камера поедет к нему" onClick={() => editor.addKey(video.currentTime)}>
            <Diamond size={12} />
          </button>
        </div>
        {!inRange && <span className="clip-frame-label">вне фрагмента</span>}
      </div>
    </div>
  );
}

/** Join transitions offered between fragments. */
export const JOIN_OPTIONS: ReadonlyArray<{ value: Transition; label: string }> = [
  { value: "fade", label: "Плавно" },
  { value: "dip", label: "Через чёрный" },
  { value: "zoom", label: "Зум" },
  { value: "blur", label: "Размытие" },
  { value: "none", label: "Склейка" },
];

/**
 * Range bar over the timeline: every fragment of the montage is shown; the active one has drag
 * handles, others are selected with a click. Diamonds are keyframes of the active fragment.
 * @param props.duration Episode duration.
 * @param props.time Current time.
 * @param props.editor Editor.
 * @param props.onSeek Seek callback.
 */
export function ClipRangeBar({ duration, time, editor, onSeek, frameSrc }: { duration: number; time: number; editor: ClipEditor; onSeek: (t: number) => void; frameSrc?: string | null | undefined }): ReactNode {
  const ref = useRef<HTMLDivElement | null>(null);
  const [dragging, setDragging] = useState<"start" | "end" | null>(null);
  const frames = useFilmstrip(frameSrc, 0, duration, 24);
  if (!duration) return null;
  const pct = (v: number): string => `${(v / duration) * 100}%`;
  const at = (clientX: number): number => {
    const r = ref.current?.getBoundingClientRect();
    return r ? Math.min(duration, Math.max(0, ((clientX - r.left) / r.width) * duration)) : 0;
  };
  const { start, end, keys, segments, active } = editor.state;
  /** Applies a drag position to the dragged handle. */
  const dragTo = (clientX: number): void => {
    if (!dragging) return;
    const t = at(clientX);
    if (dragging === "start") editor.setStart(t);
    else editor.setEnd(t);
    onSeek(t);
  };
  return (
    <div ref={ref} className="clip-range" onPointerMove={(e) => dragTo(e.clientX)} onPointerUp={() => setDragging(null)} onPointerLeave={() => setDragging(null)} onClick={(e) => e.stopPropagation()}>
      <Filmstrip frames={frames} />
      {segments.map((seg, i) =>
        i === active || !isLocalSegment(seg, editor.state.episodeId) ? null : (
          <button
            key={seg.id}
            className="clip-range-other"
            style={{ left: pct(seg.start), width: pct(seg.end - seg.start) }}
            title={`Фрагмент ${i + 1}: ${formatTime(seg.start)} – ${formatTime(seg.end)}`}
            onClick={() => {
              editor.select(i);
              onSeek(seg.start);
            }}
          >
            {i + 1}
          </button>
        ),
      )}
      {editor.state.activeLocal && (
      <div className="clip-range-sel" style={{ left: pct(start), width: pct(end - start) }}>
        <span className="clip-range-len">
          {segments.length > 1 ? `${active + 1} · ` : ""}
          {formatTime(end - start)}
        </span>
      </div>
      )}
      {editor.state.activeLocal && (["start", "end"] as const).map((h) => (
        <div
          key={h}
          className={`clip-handle ${h}`}
          style={{ left: pct(h === "start" ? start : end) }}
          role="slider"
          aria-label={h === "start" ? "Начало фрагмента" : "Конец фрагмента"}
          aria-valuenow={Math.round(h === "start" ? start : end)}
          onPointerDown={(e) => {
            e.stopPropagation();
            e.currentTarget.setPointerCapture(e.pointerId);
            setDragging(h);
          }}
          onPointerMove={(e) => dragging === h && dragTo(e.clientX)}
          onPointerUp={() => setDragging(null)}
        />
      ))}
      {keys.map((k) => (
        <button key={k.t} className="clip-key" style={{ left: pct(k.t) }} title={`Ключевой кадр ${formatTime(k.t)}`} onClick={() => onSeek(k.t)}>
          <Diamond size={10} fill="currentColor" />
        </button>
      ))}
      <div className="clip-range-head" style={{ left: pct(time) }} />
    </div>
  );
}

/**
 * Row of frame thumbnails stretched over a timeline (purely visual; pointer events pass through).
 * @param props.frames Frames in time order.
 */
export function Filmstrip({ frames }: { frames: readonly { t: number; url: string }[] }): ReactNode {
  if (!frames.length) return null;
  return (
    <div className="filmstrip" aria-hidden>
      {frames.map((f) => (
        <span key={f.t} style={f.url ? { backgroundImage: `url(${f.url})` } : undefined} />
      ))}
    </div>
  );
}

/**
 * Window of the zoomed fragment timeline: the fragment with 30 % margins (at least 6 s on each side),
 * clamped to the episode.
 * @param start Fragment start.
 * @param end Fragment end.
 * @param duration Episode duration.
 * @returns `[from, to]`.
 */
export function zoomWindow(start: number, end: number, duration: number): [number, number] {
  const pad = Math.max(6, (end - start) * 0.3);
  return [Math.max(0, start - pad), Math.min(duration || end + pad, end + pad)];
}

/**
 * Zoomed timeline of the active fragment for precise trimming: drag the edges or the whole fragment,
 * click to seek, second ticks, keyframes and the playhead. The window re-centres when a drag ends.
 * @param props.editor Editor.
 * @param props.time Current time.
 * @param props.duration Episode duration.
 * @param props.onSeek Seek callback.
 */
export function FragmentTimeline({ editor, time, duration, onSeek, frameSrc }: { editor: ClipEditor; time: number; duration: number; onSeek: (t: number) => void; frameSrc?: string | null | undefined }): ReactNode {
  const ref = useRef<HTMLDivElement | null>(null);
  const { start, end, keys } = editor.state;
  const [frozen, setFrozen] = useState<[number, number] | null>(null);
  const drag = useRef<{ kind: "start" | "end" | "move"; t0: number; s0: number; e0: number } | null>(null);
  const [from, to] = frozen ?? zoomWindow(start, end, duration);
  const span = Math.max(0.1, to - from);
  const frames = useFilmstrip(frameSrc, from, to, 14);
  const pct = (v: number): string => `${((v - from) / span) * 100}%`;
  /** Time under a pointer x. */
  const at = (clientX: number): number => {
    const r = ref.current?.getBoundingClientRect();
    return r ? from + Math.min(1, Math.max(0, (clientX - r.left) / r.width)) * span : from;
  };
  /** Starts a drag (window is frozen while dragging so it does not move under the cursor). */
  const begin = (kind: "start" | "end" | "move") => (e: RPointerEvent<HTMLElement>): void => {
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { kind, t0: at(e.clientX), s0: start, e0: end };
    setFrozen([from, to]);
  };
  const onMove = (e: RPointerEvent<HTMLElement>): void => {
    const d = drag.current;
    if (!d) return;
    const t = at(e.clientX);
    if (d.kind === "start") {
      editor.setStart(Math.min(t, d.e0 - 0.5));
      onSeek(t);
    } else if (d.kind === "end") {
      editor.setEnd(Math.max(t, d.s0 + 0.5));
      onSeek(t);
    } else {
      const dt = Math.max(-d.s0, Math.min((duration || Infinity) - d.e0, t - d.t0));
      editor.set({ start: d.s0 + dt, end: d.e0 + dt });
    }
  };
  const end_ = (): void => {
    drag.current = null;
    setFrozen(null);
  };
  // Tick every 1 s (every 5 s on long windows), labels every 5/15 s.
  const step = span > 90 ? 5 : 1;
  const labelEvery = span > 90 ? 15 : 5;
  const ticks: number[] = [];
  for (let t = Math.ceil(from / step) * step; t <= to; t += step) ticks.push(t);
  return (
    <div
      ref={ref}
      className="frag-line"
      onPointerMove={onMove}
      onPointerUp={end_}
      onPointerDown={(e) => {
        if (e.target === e.currentTarget) onSeek(at(e.clientX));
      }}
    >
      <Filmstrip frames={frames} />
      {ticks.map((t) => (
        <i key={t} className={`frag-tick ${t % labelEvery === 0 ? "major" : ""}`} style={{ left: pct(t) }}>
          {t % labelEvery === 0 && <span>{formatTime(t)}</span>}
        </i>
      ))}
      <div className="frag-sel" style={{ left: pct(start), width: `${((end - start) / span) * 100}%` }} onPointerDown={begin("move")} onPointerMove={onMove} onPointerUp={end_} title="Перетащите, чтобы сдвинуть фрагмент целиком">
        <span>{formatTime(end - start)}</span>
      </div>
      <div className="frag-handle" style={{ left: pct(start) }} onPointerDown={begin("start")} onPointerMove={onMove} onPointerUp={end_} role="slider" aria-label="Начало фрагмента" aria-valuenow={Math.round(start)}>
        <b>{formatTime(start)}</b>
      </div>
      <div className="frag-handle end" style={{ left: pct(end) }} onPointerDown={begin("end")} onPointerMove={onMove} onPointerUp={end_} role="slider" aria-label="Конец фрагмента" aria-valuenow={Math.round(end)}>
        <b>{formatTime(end)}</b>
      </div>
      {keys.map((k) => (
        <button key={k.t} className="frag-key" style={{ left: pct(k.t) }} title={`Ключевой кадр ${formatTime(k.t)}`} onPointerDown={(e) => e.stopPropagation()} onClick={() => onSeek(k.t)}>
          <Diamond size={10} fill="currentColor" />
        </button>
      ))}
      {time >= from && time <= to && <i className="frag-head" style={{ left: pct(time) }} />}
    </div>
  );
}

/** Props of {@link ClipPanel}. */
export interface ClipPanelProps {
  editor: ClipEditor;
  video: HTMLVideoElement | null;
  cues: readonly Cue[];
  subStyle: SubtitleStyle;
  caption: { title: string; line: string };
  blurFill: boolean;
  exporting: boolean;
  progress: number;
  onExport: () => void;
  onCancel: () => void;
  onClose: () => void;
  onSeek: (t: number) => void;
  /** Light stream for timeline thumbnails. */
  frameSrc?: string | null | undefined;
  /** Opens another episode at a time (to edit its fragment). */
  onOpenEpisode?: ((episodeId: number, t: number) => void) | undefined;
  /** Legacy single-range preview (unused: the panel previews fragments itself). */
  onPreview?: (() => void) | undefined;
}

/**
 * Plays fragments one after another on the main player (montage preview).
 * @param video Player video.
 * @param segs Fragments.
 * @returns Function that stops the preview.
 */
export function playFragments(video: HTMLVideoElement, segs: readonly Pick<ClipSegment, "start" | "end">[]): () => void {
  let i = 0;
  let stopped = false;
  const go = (): void => {
    const seg = segs[i];
    if (!seg || stopped) return stop();
    video.currentTime = seg.start;
    void video.play();
  };
  const onTime = (): void => {
    const seg = segs[i];
    if (!seg || video.currentTime < seg.end) return;
    i += 1;
    if (i >= segs.length) {
      video.pause();
      stop();
    } else go();
  };
  const stop = (): void => {
    stopped = true;
    video.removeEventListener("timeupdate", onTime);
  };
  video.addEventListener("timeupdate", onTime);
  go();
  return stop;
}

/** Settings tab of the panel. */
type PanelTab = "text" | "look" | "export";

/**
 * Editor panel: live 9:16 preview, montage strip (fragments + joins), active fragment tools, tabs
 * with text / look / export options.
 * @param props Component props.
 */
export function ClipPanel(props: ClipPanelProps): ReactNode {
  const { editor, video } = props;
  const s = editor.state;
  const canvas = useRef<HTMLCanvasElement | null>(null);
  const [now, setNow] = useState(0);
  const [tab, setTab] = useState<PanelTab>("text");
  const stopPreview = useRef<(() => void) | null>(null);
  useEffect(() => () => stopPreview.current?.(), []);

  // Live preview: draws the main player's current frame through the same pipeline as the export.
  useEffect(() => {
    const c = canvas.current;
    const ctx = c?.getContext("2d");
    if (!c || !ctx || !video) return;
    let raf = 0;
    const loop = (): void => {
      raf = requestAnimationFrame(loop);
      const t = video.currentTime;
      setNow(t);
      // Preview the fragment under the playhead (falls back to the active one).
      const seg = s.segments.find((x) => t >= x.start - 0.05 && t <= x.end + 0.05) ?? s.segments[s.active];
      if (!seg) return;
      const job: RenderJob = {
        src: "",
        start: seg.start,
        end: seg.end,
        keys: seg.keys,
        crop: seg.crop,
        width: c.width,
        height: c.height,
        fps: s.fps,
        bitrate: 0,
        transition: "none",
        blurFill: props.blurFill,
        cues: s.subtitles ? props.cues : [],
        subStyle: { ...props.subStyle, karaoke: s.karaoke },
        caption: s.watermark ? { title: s.caption || props.caption.title, line: props.caption.line } : null,
        font: "Onest Variable, Segoe UI, sans-serif",
      };
      drawClipFrame(ctx, video, job, Math.min(Math.max(t, seg.start), seg.end), { captionFrom: -Infinity });
    };
    loop();
    return () => cancelAnimationFrame(raf);
  }, [video, s, props.cues, props.subStyle, props.caption, props.blurFill]);

  /** Starts a preview of the given fragments on the main player. */
  const preview = (segs: readonly ClipSegment[]): void => {
    if (!video) return;
    stopPreview.current?.();
    stopPreview.current = playFragments(video, segs);
  };
  /** Nudges the active fragment's start or end by `d` seconds. */
  const nudge = (edge: "start" | "end", d: number): void => {
    const t = (edge === "start" ? s.start : s.end) + d;
    if (edge === "start") editor.setStart(t);
    else editor.setEnd(t);
    props.onSeek(t);
  };
  const out = outputSize(s.height);
  const total = montageLength(s.segments);
  const active = s.segments[s.active];

  return (
    <div className="clip-panel">
      <div className="clip-preview-wrap">
        <canvas ref={canvas} width={288} height={512} className="clip-preview" />
        <div className="row" style={{ gap: 6 }}>
          <button className="btn sm" disabled={!s.activeLocal} onClick={() => active && preview([active])} title="Проиграть текущий фрагмент">
            <Play size={13} /> Фрагмент
          </button>
          {s.segments.length > 1 && (
            <button className="btn sm" onClick={() => preview(s.segments.filter((x) => isLocalSegment(x, s.episodeId)))} title="Проиграть фрагменты этой серии подряд">
              <Clapperboard size={13} /> Весь монтаж
            </button>
          )}
        </div>
      </div>

      <div className="clip-controls">
        <div className="row">
          <Film size={16} />
          <b style={{ flex: 1 }}>
            {s.segments.length > 1 ? `Монтаж · ${s.segments.length} фрагм. · ${formatTime(total)}` : `Клип · ${formatTime(total)}`}
            {total > 60 && <span className="dim"> · Shorts/Reels — до 60–90 с</span>}
          </b>
        </div>

        <div className="montage-strip" role="list" aria-label="Фрагменты монтажа">
          {s.segments.map((seg, i) => (
            <div key={seg.id} className="montage-item" role="listitem">
              {i > 0 && (
                <select className="montage-join" value={seg.join} aria-label={`Переход к фрагменту ${i + 1}`} title="Переход между фрагментами" onChange={(e) => editor.setJoin(i, e.target.value as Transition)}>
                  {JOIN_OPTIONS.map((o) => (
                    <option key={o.value} value={o.value}>
                      {o.label}
                    </option>
                  ))}
                </select>
              )}
              <div
                className={`montage-card ${i === s.active ? "on" : ""}`}
                onClick={() => {
                  editor.select(i);
                  if (isLocalSegment(seg, s.episodeId)) props.onSeek(seg.start);
                  else if (seg.episodeId) props.onOpenEpisode?.(seg.episodeId, seg.start);
                }}
                title={isLocalSegment(seg, s.episodeId) ? undefined : `Из серии ${seg.episodeNumber ?? ""} — щёлкните, чтобы открыть её`}
              >
                <span className="montage-n">{i + 1}</span>
                {seg.episodeNumber && <span className={`montage-ep ${isLocalSegment(seg, s.episodeId) ? "" : "other"}`}>С{seg.episodeNumber}</span>}
                <span className="montage-t">
                  {formatTime(seg.start)}–{formatTime(seg.end)}
                  <small>{formatTime(seg.end - seg.start)}{seg.keys.length ? ` · ◆${seg.keys.length}` : ""}</small>
                </span>
                <span className="montage-acts" onClick={(e) => e.stopPropagation()}>
                  <button className="btn sm icon-btn" aria-label="Левее" disabled={i === 0} onClick={() => editor.moveSegment(i, -1)}>
                    <ChevronLeft size={13} />
                  </button>
                  <button className="btn sm icon-btn" aria-label="Правее" disabled={i === s.segments.length - 1} onClick={() => editor.moveSegment(i, 1)}>
                    <ChevronRight size={13} />
                  </button>
                  <button className="btn sm icon-btn" aria-label="Удалить фрагмент" disabled={s.segments.length === 1} onClick={() => editor.removeSegment(i)}>
                    <Trash2 size={12} />
                  </button>
                </span>
              </div>
            </div>
          ))}
          <button className="montage-add" onClick={() => editor.addSegment(now)} title="Новый фрагмент с текущего момента (A)">
            <Plus size={15} /> Фрагмент
          </button>
        </div>
        <div className="dim montage-hint">Можно склеивать фрагменты из разных серий: откройте другую серию — монтаж сохранится, добавьте там фрагмент кнопкой «Фрагмент» или клавишей A.</div>

        {s.activeLocal ? (
          <FragmentTimeline editor={editor} time={now} duration={video?.duration || 0} onSeek={props.onSeek} frameSrc={props.frameSrc} />
        ) : (
          <div className="frag-remote">
            <span>
              Фрагмент {s.active + 1} — из серии {active?.episodeNumber ?? ""} ({formatTime(s.start)}–{formatTime(s.end)}). Чтобы изменить его, откройте ту серию.
            </span>
            <button className="btn sm" onClick={() => active?.episodeId && props.onOpenEpisode?.(active.episodeId, active.start)}>
              Открыть серию {active?.episodeNumber ?? ""}
            </button>
          </div>
        )}

        <div className="clip-tools">
          <div className="clip-edge">
            <button className="btn sm" onClick={() => editor.setStart(now)} title="Начало фрагмента = текущий момент (Q)">
              <Flag size={13} /> Начало <kbd>Q</kbd>
            </button>
            <button className="btn sm icon-btn" aria-label="Начало раньше" onClick={() => nudge("start", -0.5)}>−½</button>
            <button className="btn sm icon-btn" aria-label="Начало позже" onClick={() => nudge("start", 0.5)}>+½</button>
          </div>
          <div className="clip-edge">
            <button className="btn sm" onClick={() => editor.setEnd(now)} title="Конец фрагмента = текущий момент (E)">
              <FlagOff size={13} /> Конец <kbd>E</kbd>
            </button>
            <button className="btn sm icon-btn" aria-label="Конец раньше" onClick={() => nudge("end", -0.5)}>−½</button>
            <button className="btn sm icon-btn" aria-label="Конец позже" onClick={() => nudge("end", 0.5)}>+½</button>
          </div>
          <button className="btn sm" onClick={() => editor.addKey(now)} title="Ключевой кадр камеры в текущем моменте (G)">
            <Diamond size={12} /> Ключ <kbd>G</kbd>
          </button>
        </div>

        <div className="clip-keys">
          {s.keys.length === 0 && <span className="dim">Камера неподвижна. Сдвиньте рамку на видео в другой момент — появится ключевой кадр, и камера плавно поедет между ними. Колесо над рамкой — зум.</span>}
          {s.keys.map((k) => (
            <span key={k.t} className="clip-key-chip">
              <button className="chip-link" onClick={() => props.onSeek(k.t)}>
                <Diamond size={10} fill="currentColor" /> {formatTime(k.t)}
                {k.zoom > 1.01 ? ` · ×${k.zoom.toFixed(1)}` : ""}
              </button>
              <button className="chip-x" aria-label="Удалить ключевой кадр" onClick={() => editor.removeKey(k.t)}>
                <Trash2 size={11} />
              </button>
            </span>
          ))}
        </div>

        <Segmented<PanelTab>
          label="Настройки клипа"
          value={tab}
          onChange={setTab}
          options={[
            { value: "text", label: <><Type size={13} /> Текст</> },
            { value: "look", label: <><Sparkles size={13} /> Вид</> },
            { value: "export", label: <><Settings2 size={13} /> Экспорт</> },
          ]}
        />
        {tab === "text" && (
          <div className="stack" style={{ gap: 10 }}>
            <input className="input" placeholder="Подпись клипа (по умолчанию — название тайтла)" value={s.caption} onChange={(e) => editor.set({ caption: e.target.value })} />
            <div className="clip-opts">
              <label className="row">
                <Switch label="Субтитры" checked={s.subtitles} onChange={(v) => editor.set({ subtitles: v })} /> Субтитры{props.cues.length ? "" : " (выберите дорожку в плеере)"}
              </label>
              <label className="row">
                <Switch label="Караоке" checked={s.karaoke} onChange={(v) => editor.set({ karaoke: v })} /> Подсветка слова
              </label>
              <label className="row">
                <Switch label="Подпись" checked={s.watermark} onChange={(v) => editor.set({ watermark: v })} /> Название, серия, озвучка
              </label>
            </div>
          </div>
        )}
        {tab === "look" && (
          <div className="row wrap">
            <span className="muted">Начало и конец</span>
            <Segmented<string>
              label="Переход в начале и в конце"
              value={s.transition}
              onChange={(v) => editor.set({ transition: v })}
              options={[
                { value: "none", label: "Нет" },
                { value: "fade", label: "Затемнение" },
                { value: "zoom", label: "Зум" },
                { value: "blur", label: "Размытие" },
              ]}
            />
          </div>
        )}
        {tab === "export" && (
          <div className="row wrap">
            <Segmented<number> label="Размер" value={s.height} onChange={(v) => editor.set({ height: v })} options={CLIP_SIZES.map((x) => ({ value: x.height, label: x.label }))} />
            <Segmented<number> label="Кадров в секунду" value={s.fps} onChange={(v) => editor.set({ fps: v })} options={[{ value: 30, label: "30 fps" }, { value: 60, label: "60 fps" }]} />
          </div>
        )}

        {props.exporting ? (
          <div className="stack" style={{ gap: 6 }}>
            <div className="progress">
              <i style={{ width: `${Math.round(props.progress * 100)}%` }} />
            </div>
            <div className="row">
              <Loader2 size={14} className="spin" />
              <span style={{ flex: 1 }}>Сохраняю {Math.round(props.progress * 100)}% — запись идёт в реальном времени, не сворачивайте окно</span>
              <button className="btn sm ghost" onClick={props.onCancel}>
                Отмена
              </button>
            </div>
          </div>
        ) : (
          <button className="btn accent" onClick={props.onExport}>
            <Download size={15} /> Сохранить {s.segments.length > 1 ? "монтаж" : "клип"} {out.width}×{out.height} · {formatTime(total)}
          </button>
        )}
      </div>
    </div>
  );
}
