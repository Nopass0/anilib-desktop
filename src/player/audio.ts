/**
 * Player audio processing with the Web Audio API:
 * video → 10-band EQ → stereo width (mid/side) → loudness normaliser (compressor + make-up gain)
 * → boost → speakers.
 *
 * The graph is created once per `<video>` element (a media element can be attached to only one
 * source node) and its parameters are updated smoothly afterwards, without clicks.
 * @module player/audio
 */
import type { AudioSettings } from "../lib/types";

/** EQ band centre frequencies (Hz). */
export const EQ_BANDS: readonly number[] = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];

/** EQ preset. */
export interface EqPreset {
  id: string;
  name: string;
  gains: readonly number[];
  /** Stereo width suggested by the preset (undefined = keep). */
  width?: number;
  /** Turn normalisation on. */
  normalize?: boolean;
}

/** Built-in presets. */
export const EQ_PRESETS: readonly EqPreset[] = [
  { id: "flat", name: "Ровно", gains: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0], width: 1 },
  { id: "deep", name: "Глубокий стерео", gains: [3, 2.5, 1.5, 0, -0.5, 0, 0.5, 1.5, 2, 2], width: 1.6 },
  { id: "voice", name: "Чёткие голоса", gains: [-3, -2, -1, 0, 1.5, 3, 3.5, 2.5, 1, 0], normalize: true },
  { id: "cinema", name: "Кино", gains: [4, 3, 1.5, 0, -1, -0.5, 0.5, 2, 3, 3], width: 1.35 },
  { id: "bass", name: "Больше баса", gains: [6, 5, 3.5, 1.5, 0, 0, 0, 0, 0, 0] },
  { id: "music", name: "Опенинги", gains: [3.5, 2.5, 0.5, -1, -1.5, -0.5, 1, 2.5, 3.5, 4], width: 1.3 },
  { id: "night", name: "Ночь", gains: [-4, -3, -1.5, 0, 0.5, 1.5, 1.5, 0.5, -1, -2], normalize: true, width: 0.9 },
];

/**
 * Converts decibels to a linear gain.
 * @param db Decibels.
 */
export function dbToGain(db: number): number {
  return 10 ** (db / 20);
}

/**
 * Mid/side matrix coefficients for a stereo width.
 *
 * L' = a·L + b·R, R' = b·L + a·R with a = (1 + w) / 2, b = (1 − w) / 2.
 * w = 1 keeps the original, w = 0 is mono, w > 1 widens the image.
 * @param width Stereo width 0..2.
 * @returns `[a, b]`.
 */
export function widthMatrix(width: number): [number, number] {
  const w = Math.min(2, Math.max(0, width));
  return [(1 + w) / 2, (1 - w) / 2];
}

/**
 * Applies a preset to audio settings.
 * @param a Current settings.
 * @param id Preset id.
 * @returns New settings (enabled).
 */
export function applyEqPreset(a: AudioSettings, id: string): AudioSettings {
  const p = EQ_PRESETS.find((x) => x.id === id) ?? EQ_PRESETS[0];
  if (!p) return a;
  return { ...a, enabled: true, preset: p.id, gains: [...p.gains], stereoWidth: p.width ?? a.stereoWidth, normalize: p.normalize ?? a.normalize };
}

/** Live audio graph bound to one video element. */
export class AudioEngine {
  readonly ctx: AudioContext;
  private readonly eq: BiquadFilterNode[];
  private readonly ll: GainNode;
  private readonly lr: GainNode;
  private readonly rl: GainNode;
  private readonly rr: GainNode;
  private readonly comp: DynamicsCompressorNode;
  private readonly makeup: GainNode;
  private readonly bypassComp: GainNode;
  private readonly boost: GainNode;

  /**
   * Builds the graph.
   * @param video Media element (must be CORS-clean).
   */
  constructor(video: HTMLVideoElement) {
    const ctx = new AudioContext({ latencyHint: "playback" });
    this.ctx = ctx;
    const src = ctx.createMediaElementSource(video);
    this.eq = EQ_BANDS.map((f, i) => {
      const b = ctx.createBiquadFilter();
      b.type = i === 0 ? "lowshelf" : i === EQ_BANDS.length - 1 ? "highshelf" : "peaking";
      b.frequency.value = f;
      b.Q.value = 1.1;
      return b;
    });
    let node: AudioNode = src;
    for (const b of this.eq) {
      node.connect(b);
      node = b;
    }
    // Stereo width: 2×2 matrix built from split channels.
    const split = ctx.createChannelSplitter(2);
    const merge = ctx.createChannelMerger(2);
    node.connect(split);
    this.ll = ctx.createGain();
    this.lr = ctx.createGain();
    this.rl = ctx.createGain();
    this.rr = ctx.createGain();
    split.connect(this.ll, 0);
    split.connect(this.rl, 0);
    split.connect(this.lr, 1);
    split.connect(this.rr, 1);
    this.ll.connect(merge, 0, 0);
    this.lr.connect(merge, 0, 0);
    this.rl.connect(merge, 0, 1);
    this.rr.connect(merge, 0, 1);
    // Normaliser branch and bypass branch, cross-faded by gains.
    this.comp = ctx.createDynamicsCompressor();
    this.comp.threshold.value = -26;
    this.comp.knee.value = 24;
    this.comp.ratio.value = 4;
    this.comp.attack.value = 0.004;
    this.comp.release.value = 0.25;
    this.makeup = ctx.createGain();
    this.bypassComp = ctx.createGain();
    this.boost = ctx.createGain();
    merge.connect(this.comp);
    this.comp.connect(this.makeup);
    this.makeup.connect(this.boost);
    merge.connect(this.bypassComp);
    this.bypassComp.connect(this.boost);
    this.boost.connect(ctx.destination);
    // Contexts start suspended until a user gesture; resume when playback starts.
    video.addEventListener("play", () => void ctx.resume());
  }

  /**
   * Updates all parameters with a short ramp (no clicks).
   * @param a Audio settings.
   */
  apply(a: AudioSettings): void {
    const t = this.ctx.currentTime;
    const ramp = (p: AudioParam, v: number): void => void p.setTargetAtTime(v, t, 0.03);
    const on = a.enabled;
    this.eq.forEach((b, i) => ramp(b.gain, on ? (a.gains[i] ?? 0) : 0));
    const [m, s] = widthMatrix(on ? a.stereoWidth : 1);
    ramp(this.ll.gain, m);
    ramp(this.rr.gain, m);
    ramp(this.lr.gain, s);
    ramp(this.rl.gain, s);
    const norm = on && a.normalize;
    ramp(this.makeup.gain, norm ? dbToGain(7) : 0);
    ramp(this.bypassComp.gain, norm ? 0 : 1);
    ramp(this.boost.gain, dbToGain(on ? a.boost : 0));
  }

  /** Releases the audio context. */
  close(): void {
    void this.ctx.close();
  }
}
