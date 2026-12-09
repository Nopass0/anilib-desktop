/**
 * Clip renderer: plays the selected range of the episode (best available quality, from the local
 * proxy cache) in a hidden video element and draws every frame into a vertical canvas:
 * blurred background fill, eased crop "camera", start/end transitions, burned-in subtitles with
 * karaoke highlight and a caption with title / episode / voice-over / quality. The canvas stream
 * plus the episode audio (Web Audio, silent to the speakers) is encoded by `MediaRecorder` into
 * MP4 (H.264/AAC) or WebM as a fallback. Rendering happens in real time.
 *
 * Montage: several fragments are recorded one after another. Between them the recorder is paused
 * while the hidden video seeks, the audio is ramped down/up (no clicks) and the next fragment starts
 * with a join transition drawn over a frozen copy of the previous fragment's last frame.
 * @module clipRender
 */
import { cropAt, cropRect, joinAt, montageLength, transitionAt, type ClipSegment, type Crop, type CropKey, type JoinState } from "./clip";
import { activeCues, drawSubtitles, type Cue, type SubtitleStyle } from "./subtitles";

/** Everything needed to render one clip. */
export interface RenderJob {
  /** Local stream URL of the episode (CORS-clean). */
  src: string;
  start: number;
  end: number;
  keys: readonly CropKey[];
  crop: Crop;
  width: number;
  height: number;
  fps: number;
  /** Mbit/s. */
  bitrate: number;
  transition: string;
  blurFill: boolean;
  /** Subtitles to burn in (empty = none). */
  cues: readonly Cue[];
  subStyle: SubtitleStyle;
  /** Caption lines (empty = no caption). */
  caption: { title: string; line: string } | null;
  /** Font family for text. */
  font: string;
  /** Montage fragments; when absent the clip is the single range `start..end`. */
  segments?: readonly ClipSegment[] | undefined;
}

/** Extra drawing state for montage fragments. */
export interface FrameExtras {
  /** Which outer edges of the whole clip this fragment owns. */
  edges?: { in: boolean; out: boolean };
  /** Join into this fragment: state and the frozen last frame of the previous one. */
  join?: { state: JoinState; prev: CanvasImageSource } | null;
  /** Time the caption fade-in starts from (−∞ = fully shown). */
  captionFrom?: number;
}

/** Render result. */
export interface RenderResult {
  blob: Blob;
  ext: "mp4" | "webm";
  /** JPEG cover grabbed at ~35 % of the clip. */
  cover: Blob | null;
}

/** Candidate recorder formats, best first. */
export const MIME_CANDIDATES: readonly string[] = [
  "video/mp4;codecs=avc1.640033,mp4a.40.2",
  "video/mp4;codecs=avc1.4D4033,mp4a.40.2",
  "video/mp4;codecs=avc1,mp4a",
  "video/mp4",
  "video/webm;codecs=vp9,opus",
  "video/webm;codecs=vp8,opus",
  "video/webm",
];

/**
 * Picks the best supported recorder format.
 * @param isSupported `MediaRecorder.isTypeSupported` (injectable for tests).
 * @returns MIME type and file extension.
 */
export function pickMime(isSupported: (m: string) => boolean): { mime: string; ext: "mp4" | "webm" } {
  const mime = MIME_CANDIDATES.find((m) => isSupported(m)) ?? "video/webm";
  return { mime, ext: mime.startsWith("video/mp4") ? "mp4" : "webm" };
}

/**
 * Fragments of a job (the single range when the job has none).
 * @param job Render job.
 * @returns Copies of the fragments, in order.
 */
export function jobSegments(job: Pick<RenderJob, "segments" | "start" | "end" | "keys" | "crop">): ClipSegment[] {
  if (job.segments?.length) return job.segments.map((x) => ({ ...x }));
  return [{ id: 0, start: job.start, end: job.end, keys: [...job.keys], crop: job.crop, join: "none" }];
}

/**
 * Waits for a media event.
 * @param el Element.
 * @param ev Event name.
 */
function once(el: HTMLMediaElement, ev: string): Promise<void> {
  return new Promise((resolve, reject) => {
    const ok = (): void => (cleanup(), resolve());
    const fail = (): void => (cleanup(), reject(new Error("Не удалось загрузить видео для клипа")));
    const cleanup = (): void => {
      el.removeEventListener(ev, ok);
      el.removeEventListener("error", fail);
    };
    el.addEventListener(ev, ok);
    el.addEventListener("error", fail);
  });
}

/**
 * Draws one output frame.
 * @param ctx Output context.
 * @param video Source video.
 * @param job Render job (its `start/end/keys/crop` describe the current fragment).
 * @param t Episode time.
 * @param extras Montage state (edges, join, caption timing).
 */
export function drawClipFrame(ctx: CanvasRenderingContext2D, video: HTMLVideoElement, job: RenderJob, t: number, extras: FrameExtras = {}): void {
  const { width: W, height: H } = job;
  const sw = video.videoWidth;
  const sh = video.videoHeight;
  if (!sw || !sh) return;
  const tr = transitionAt(job.transition, t, job.start, job.end, 0.45, extras.edges);
  const js = extras.join?.state;
  ctx.save();
  ctx.fillStyle = "#000";
  ctx.fillRect(0, 0, W, H);
  ctx.globalAlpha = tr.alpha;
  if (job.blurFill) {
    // Background: the whole frame, cover-scaled, blurred and darkened.
    const s = Math.max(W / sw, H / sh);
    ctx.filter = `blur(${Math.round(H / 40)}px) brightness(0.55) saturate(1.2)`;
    ctx.drawImage(video, (W - sw * s) / 2, (H - sh * s) / 2, sw * s, sh * s);
    ctx.filter = "none";
  }
  const r = cropRect(sw, sh, cropAt(job.keys, t, job.crop), W / H);
  if (tr.blur > 0) ctx.filter = `blur(${(tr.blur * H) / 1080}px)`;
  const scale = tr.scale * (js?.scale ?? 1);
  const dw = W * scale;
  const dh = H * scale;
  ctx.drawImage(video, r.x, r.y, r.w, r.h, (W - dw) / 2, (H - dh) / 2, dw, dh);
  ctx.filter = "none";
  ctx.restore();

  // Join: frozen previous frame on top, fading out (optionally blurred), and dip-to-black.
  if (js && extras.join) {
    ctx.save();
    if (js.prevAlpha > 0) {
      ctx.globalAlpha = js.prevAlpha;
      if (js.blur > 0) ctx.filter = `blur(${(js.blur * H) / 1080}px)`;
      ctx.drawImage(extras.join.prev, 0, 0, W, H);
      ctx.filter = "none";
    }
    if (js.black > 0) {
      ctx.globalAlpha = Math.min(1, js.black);
      ctx.fillStyle = "#000";
      ctx.fillRect(0, 0, W, H);
    }
    ctx.restore();
  }

  if (job.caption) drawCaption(ctx, job, t, extras.captionFrom ?? job.start);
  if (job.cues.length) {
    const st = job.subStyle.offset;
    ctx.save();
    ctx.globalAlpha = tr.alpha;
    drawSubtitles(ctx, activeCues(job.cues, t - st), t - st, { ...job.subStyle, margin: Math.max(0.12, job.subStyle.margin) }, W, H, job.font);
    ctx.restore();
  }
}

/**
 * Draws the title caption at the top (fades in during the first second of the clip).
 * @param ctx Context.
 * @param job Job.
 * @param t Time.
 * @param from Time the fade-in starts (−∞ = fully visible).
 */
function drawCaption(ctx: CanvasRenderingContext2D, job: RenderJob, t: number, from: number): void {
  if (!job.caption) return;
  const { width: W, height: H } = job;
  const a = Number.isFinite(from) ? Math.min(1, Math.max(0, (t - from) / 0.8)) : 1;
  ctx.save();
  ctx.globalAlpha = a;
  const g = ctx.createLinearGradient(0, 0, 0, H * 0.18);
  g.addColorStop(0, "rgba(0,0,0,0.65)");
  g.addColorStop(1, "rgba(0,0,0,0)");
  ctx.fillStyle = g;
  ctx.fillRect(0, 0, W, H * 0.18);
  ctx.textAlign = "center";
  ctx.fillStyle = "#fff";
  const big = Math.round(H * 0.026);
  ctx.font = `700 ${big}px ${job.font}`;
  ctx.fillText(fitText(ctx, job.caption.title, W * 0.88), W / 2, H * 0.06);
  ctx.font = `500 ${Math.round(big * 0.62)}px ${job.font}`;
  ctx.fillStyle = "rgba(255,255,255,0.78)";
  ctx.fillText(fitText(ctx, job.caption.line, W * 0.88), W / 2, H * 0.06 + big * 1.15);
  ctx.restore();
}

/**
 * Truncates text with an ellipsis to fit a width.
 * @param ctx Context with the font set.
 * @param s Text.
 * @param max Width.
 */
export function fitText(ctx: Pick<CanvasRenderingContext2D, "measureText">, s: string, max: number): string {
  if (ctx.measureText(s).width <= max) return s;
  let out = s;
  while (out.length > 1 && ctx.measureText(`${out}…`).width > max) out = out.slice(0, -1);
  return `${out.trimEnd()}…`;
}

/**
 * Renders a clip (single range or montage) in real time.
 * @param job Render job.
 * @param onProgress Called with 0..1 over the whole montage.
 * @param signal Abort signal (stops and rejects with `AbortError`).
 * @returns Encoded video and cover.
 */
export async function renderClip(job: RenderJob, onProgress: (p: number) => void, signal?: AbortSignal): Promise<RenderResult> {
  const segs = jobSegments(job);
  const first = segs[0];
  if (!first) throw new Error("Пустой клип");
  const video = document.createElement("video");
  video.crossOrigin = "anonymous";
  video.preload = "auto";
  video.playsInline = true;
  video.src = first.src ?? job.src;
  await once(video, "loadedmetadata");
  video.currentTime = first.start;
  await once(video, "seeked");

  const canvas = document.createElement("canvas");
  canvas.width = job.width;
  canvas.height = job.height;
  const ctx = canvas.getContext("2d", { alpha: false });
  if (!ctx) throw new Error("Холст недоступен");
  ctx.imageSmoothingQuality = "high";
  // Frozen last frame of the previous fragment (for joins).
  const prev = document.createElement("canvas");
  prev.width = job.width;
  prev.height = job.height;
  const prevCtx = prev.getContext("2d");

  const audio = new AudioContext();
  const source = audio.createMediaElementSource(video);
  const gain = audio.createGain();
  const dest = audio.createMediaStreamDestination();
  source.connect(gain).connect(dest); // not connected to speakers → silent render
  const stream = canvas.captureStream(job.fps);
  for (const tr of dest.stream.getAudioTracks()) stream.addTrack(tr);

  const { mime, ext } = pickMime((m) => MediaRecorder.isTypeSupported(m));
  const rec = new MediaRecorder(stream, { mimeType: mime, videoBitsPerSecond: job.bitrate * 1_000_000, audioBitsPerSecond: 192_000 });
  const chunks: Blob[] = [];
  rec.ondataavailable = (e) => e.data.size && chunks.push(e.data);
  const stopped = new Promise<void>((r) => (rec.onstop = () => r()));

  let cover: Blob | null = null;
  let aborted = false;
  const total = Math.max(0.1, montageLength(segs));
  let doneBefore = 0;
  const onAbort = (): void => {
    aborted = true;
    video.pause();
  };
  signal?.addEventListener("abort", onAbort);

  try {
    await audio.resume();
    for (let i = 0; i < segs.length; i++) {
      const seg = segs[i] as ClipSegment;
      const segJob: RenderJob = { ...job, start: seg.start, end: seg.end, keys: seg.keys, crop: seg.crop, cues: seg.cues ?? job.cues };
      const edges = { in: i === 0, out: i === segs.length - 1 };
      const hasJoin = i > 0 && seg.join !== "none";
      if (i > 0) {
        // A fragment from another episode: switch the source first (audio graph stays connected).
        const src = seg.src ?? job.src;
        if (video.src !== src) {
          video.src = src;
          await once(video, "loadedmetadata");
        }
        video.currentTime = seg.start;
        await once(video, "seeked");
      }
      /** Montage state of this fragment at time `t`. */
      const extrasAt = (t: number): FrameExtras => ({
        edges,
        captionFrom: i === 0 ? first.start : -Infinity,
        join: hasJoin ? { state: joinAt(seg.join, t - seg.start), prev } : null,
      });
      drawClipFrame(ctx, video, segJob, seg.start, extrasAt(seg.start));
      if (i === 0) rec.start(500);
      else if (rec.state === "paused") rec.resume();
      gain.gain.setTargetAtTime(1, audio.currentTime, 0.02);
      await video.play();

      await new Promise<void>((resolve, reject) => {
        let raf = 0;
        /** Per-frame draw at display rate (smooth camera even for 24 fps sources). */
        const loop = (): void => {
          if (aborted) {
            cancelAnimationFrame(raf);
            reject(new DOMException("Отменено", "AbortError"));
            return;
          }
          const t = video.currentTime;
          drawClipFrame(ctx, video, segJob, Math.min(t, seg.end), extrasAt(t));
          const p = (doneBefore + Math.min(seg.end - seg.start, t - seg.start)) / total;
          onProgress(Math.min(1, Math.max(0, p)));
          if (!cover && p > 0.35) canvas.toBlob((b) => (cover = b), "image/jpeg", 0.85);
          // Fade the audio over the last 60 ms of an inner fragment so cuts do not click.
          if (seg.end - t < 0.06 && i < segs.length - 1) gain.gain.setTargetAtTime(0, audio.currentTime, 0.015);
          if (t >= seg.end || video.ended) {
            video.pause();
            resolve();
            return;
          }
          raf = requestAnimationFrame(loop);
        };
        raf = requestAnimationFrame(loop);
      });
      doneBefore += seg.end - seg.start;
      if (i < segs.length - 1) {
        prevCtx?.drawImage(canvas, 0, 0);
        if (rec.state === "recording") rec.pause();
      }
    }
  } finally {
    signal?.removeEventListener("abort", onAbort);
    if (rec.state !== "inactive") rec.stop();
  }
  await stopped;
  stream.getTracks().forEach((t) => t.stop());
  void audio.close();
  video.removeAttribute("src");
  video.load();
  onProgress(1);
  return { blob: new Blob(chunks, { type: mime }), ext, cover };
}
