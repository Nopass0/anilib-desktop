/**
 * Subtitles: parsing (WebVTT and ASS/SSA), lookup by time, per-word timing for karaoke highlighting
 * and canvas rendering shared by the player overlay and the clip renderer.
 * @module subtitles
 */

/** A timed word inside a cue. */
export interface CueWord {
  text: string;
  start: number;
  end: number;
}

/** One subtitle cue. */
export interface Cue {
  start: number;
  end: number;
  /** Plain text, lines separated by `\n`. */
  text: string;
  /** Exact word timings when the source has them (ASS `\k` tags). */
  words?: CueWord[];
}

/**
 * Parses a timestamp: `HH:MM:SS.mmm`, `MM:SS.mmm`, `H:MM:SS.cc` (ASS) or with `,` decimals (SRT).
 * @param s Timestamp.
 * @returns Seconds, or `NaN` when malformed.
 */
export function parseTime(s: string): number {
  const m = /^(?:(\d+):)?(\d{1,2}):(\d{1,2})(?:[.,](\d{1,3}))?$/.exec(s.trim());
  if (!m) return Number.NaN;
  const frac = m[4] ? Number(`0.${m[4]}`) : 0;
  return Number(m[1] ?? 0) * 3600 + Number(m[2]) * 60 + Number(m[3]) + frac;
}

/**
 * Removes markup from a VTT cue payload (`<i>`, `<c.x>`, `<00:01.000>` …) and decodes entities.
 * @param s Raw payload.
 */
function cleanVtt(s: string): string {
  return s
    .replace(/<[^>]+>/g, "")
    .replace(/&amp;/g, "&")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&nbsp;/g, " ")
    .trim();
}

/**
 * Parses WebVTT (also accepts SRT).
 * @param text File contents.
 * @returns Cues sorted by start.
 */
export function parseVtt(text: string): Cue[] {
  const cues: Cue[] = [];
  const blocks = text.replace(/\r/g, "").split(/\n{2,}/);
  for (const block of blocks) {
    const lines = block.split("\n");
    const i = lines.findIndex((l) => l.includes("-->"));
    if (i < 0) continue;
    const [a, rest] = (lines[i] ?? "").split("-->");
    const start = parseTime(a ?? "");
    const end = parseTime((rest ?? "").trim().split(/\s+/)[0] ?? "");
    const body = cleanVtt(lines.slice(i + 1).join("\n"));
    if (Number.isFinite(start) && Number.isFinite(end) && end > start && body) cues.push({ start, end, text: body });
  }
  return cues.sort((x, y) => x.start - y.start);
}

/**
 * Parses an ASS/SSA script. Dialogue lines become cues; override tags are removed, `\N` becomes a
 * line break and karaoke tags (`\k`, `\kf`, `\ko`, centiseconds) give exact word timings.
 * Drawing commands (`\p1`) and empty lines are skipped.
 * @param text File contents.
 * @returns Cues sorted by start.
 */
export function parseAss(text: string): Cue[] {
  const lines = text.replace(/\r/g, "").split("\n");
  let format: string[] = ["Layer", "Start", "End", "Style", "Name", "MarginL", "MarginR", "MarginV", "Effect", "Text"];
  let inEvents = false;
  const cues: Cue[] = [];
  for (const line of lines) {
    if (/^\[events\]/i.test(line.trim())) {
      inEvents = true;
      continue;
    }
    if (/^\[/.test(line.trim())) {
      inEvents = false;
      continue;
    }
    if (!inEvents) continue;
    if (/^format:/i.test(line)) {
      format = line.slice(line.indexOf(":") + 1).split(",").map((s) => s.trim());
      continue;
    }
    if (!/^dialogue:/i.test(line)) continue;
    const parts = line.slice(line.indexOf(":") + 1).split(",");
    const textIdx = format.findIndex((f) => f.toLowerCase() === "text");
    const get = (name: string): string => parts[format.findIndex((f) => f.toLowerCase() === name)]?.trim() ?? "";
    const raw = parts.slice(textIdx).join(",");
    if (/\\p[1-9]/.test(raw)) continue;
    const start = parseTime(get("start"));
    const end = parseTime(get("end"));
    if (!Number.isFinite(start) || !Number.isFinite(end) || end <= start) continue;
    // Karaoke timings: split by override blocks, accumulate \k durations.
    const words: CueWord[] = [];
    let t = start;
    let hasK = false;
    const re = /\{([^}]*)\}|([^{]+)/g;
    let m: RegExpExecArray | null;
    let pending = 0;
    while ((m = re.exec(raw))) {
      if (m[1] !== undefined) {
        const k = /\\k[fo]?(\d+)/i.exec(m[1]);
        if (k) {
          hasK = true;
          pending = Number(k[1]) / 100;
        }
      } else if (m[2] !== undefined) {
        const seg = m[2].replace(/\\N/g, " ").replace(/\\[nh]/g, " ");
        if (pending > 0 && seg.trim()) words.push({ text: seg.trim(), start: t, end: t + pending });
        t += pending;
        pending = 0;
      }
    }
    const plain = raw
      .replace(/\{[^}]*\}/g, "")
      .replace(/\\N/g, "\n")
      .replace(/\\n/g, "\n")
      .replace(/\\h/g, " ")
      .split("\n")
      .map((s) => s.trim())
      .filter(Boolean)
      .join("\n");
    if (!plain) continue;
    const cue: Cue = { start, end, text: plain };
    if (hasK && words.length) cue.words = words;
    cues.push(cue);
  }
  // Merge simultaneous duplicates (signs layered with the same text).
  const out: Cue[] = [];
  for (const c of cues.sort((x, y) => x.start - y.start)) {
    const dup = out.find((o) => o.start === c.start && o.end === c.end && o.text === c.text);
    if (!dup) out.push(c);
  }
  return out;
}

/**
 * Parses subtitles by format.
 * @param text File contents.
 * @param format `vtt`, `ass`, `ssa` or `srt` (auto-detected when unknown).
 */
export function parseSubtitles(text: string, format: string): Cue[] {
  const f = format.toLowerCase();
  if (f === "ass" || f === "ssa" || /^\s*\[script info\]/i.test(text)) return parseAss(text);
  return parseVtt(text);
}

/**
 * Cues active at time `t` (binary search + short scan, cues may overlap).
 * @param cues Sorted cues.
 * @param t Time in seconds.
 */
export function activeCues(cues: readonly Cue[], t: number): Cue[] {
  let lo = 0;
  let hi = cues.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if ((cues[mid]?.start ?? 0) <= t) lo = mid + 1;
    else hi = mid;
  }
  const out: Cue[] = [];
  for (let i = lo - 1; i >= 0 && i >= lo - 12; i--) {
    const c = cues[i];
    if (c && c.start <= t && t < c.end) out.unshift(c);
  }
  return out;
}

/**
 * Word timings of a cue: exact ones from the source, otherwise distributed over 92 % of the cue
 * proportionally to word length (speech rarely fills the very end of a cue).
 * @param cue Cue.
 */
export function cueWords(cue: Cue): CueWord[] {
  if (cue.words?.length) return cue.words;
  const tokens = cue.text.split(/\s+/).filter(Boolean);
  const total = tokens.reduce((s, w) => s + Math.max(2, w.length), 0) || 1;
  const span = (cue.end - cue.start) * 0.92;
  let t = cue.start;
  return tokens.map((w) => {
    const d = (span * Math.max(2, w.length)) / total;
    const word = { text: w, start: t, end: t + d };
    t += d;
    return word;
  });
}

/**
 * Index of the word being spoken at `t` (−1 before the first word).
 * @param words Word timings.
 * @param t Time in seconds.
 */
export function currentWordIndex(words: readonly CueWord[], t: number): number {
  let idx = -1;
  for (let i = 0; i < words.length; i++) if ((words[i]?.start ?? Infinity) <= t) idx = i;
  return idx;
}

/** Visual style shared by the overlay and the clip renderer (mirrors Rust `SubtitleStyle`). */
export interface SubtitleStyle {
  enabled: boolean;
  size: number;
  position: "bottom" | "top" | string;
  margin: number;
  background: "none" | "shadow" | "box" | "glass" | string;
  color: string;
  highlight: string;
  animation: "none" | "fade" | "pop" | "slide" | "blur" | string;
  karaoke: boolean;
  /** YouTube-style: words appear progressively as they are spoken. */
  reveal: boolean;
  weight: number;
  offset: number;
}

/**
 * Appearance progress of a cue for animations: 0 → 1 during the first 180 ms, 1 → 0 during the last 140 ms.
 * @param cue Cue.
 * @param t Time.
 */
export function cueEnvelope(cue: Cue, t: number): number {
  const a = Math.min(1, Math.max(0, (t - cue.start) / 0.18));
  const b = Math.min(1, Math.max(0, (cue.end - t) / 0.14));
  return Math.min(a, b);
}

/**
 * Wraps words into lines that fit `maxWidth` using the context's current font.
 * @param ctx Canvas context.
 * @param words Words.
 * @param maxWidth Maximum line width.
 * @returns Lines as arrays of word indices.
 */
export function wrapWords(ctx: Pick<CanvasRenderingContext2D, "measureText">, words: readonly string[], maxWidth: number): number[][] {
  const lines: number[][] = [];
  let cur: number[] = [];
  let width = 0;
  const space = ctx.measureText(" ").width;
  words.forEach((w, i) => {
    const ww = ctx.measureText(w).width;
    if (cur.length && width + space + ww > maxWidth) {
      lines.push(cur);
      cur = [];
      width = 0;
    }
    width += (cur.length ? space : 0) + ww;
    cur.push(i);
  });
  if (cur.length) lines.push(cur);
  return lines;
}

/**
 * Draws active cues onto a canvas (used for burned-in clip subtitles).
 * @param ctx 2D context.
 * @param cues Active cues.
 * @param t Current time (already offset-corrected).
 * @param style Style.
 * @param w Canvas width.
 * @param h Canvas height.
 * @param font Font family.
 */
export function drawSubtitles(ctx: CanvasRenderingContext2D, cues: readonly Cue[], t: number, style: SubtitleStyle, w: number, h: number, font: string): void {
  if (!cues.length) return;
  const size = Math.round(h * style.size * 0.62);
  ctx.save();
  ctx.font = `${style.weight} ${size}px ${font}`;
  ctx.textBaseline = "alphabetic";
  ctx.textAlign = "left";
  const lh = size * 1.25;
  const blocks = cues.map((cue) => {
    const words = cueWords(cue);
    let offset = 0;
    const lines = cue.text.split("\n").flatMap((l) => {
      // Re-wrap each source line; map back to the global word index (counted cumulatively).
      const tokens = l.split(/\s+/).filter(Boolean);
      const base = offset;
      offset += tokens.length;
      return wrapWords(ctx, tokens, w * 0.86).map((idx) => idx.map((i) => base + i));
    });
    return { cue, words, lines };
  });
  const totalLines = blocks.reduce((s, b) => s + b.lines.length, 0);
  let y = style.position === "top" ? h * style.margin + lh : h - h * style.margin - (totalLines - 1) * lh;
  for (const { cue, words, lines } of blocks) {
    const env = style.animation === "none" ? 1 : cueEnvelope(cue, t);
    const cur = currentWordIndex(words, t);
    for (const line of lines) {
      const texts = line.map((i) => words[i]?.text ?? "");
      const lineW = texts.reduce((s, x) => s + ctx.measureText(x).width, 0) + ctx.measureText(" ").width * (texts.length - 1);
      let x = (w - lineW) / 2;
      const dy = style.animation === "slide" ? (1 - env) * size * 0.6 : 0;
      const scale = style.animation === "pop" ? 0.85 + 0.15 * env : 1;
      ctx.globalAlpha = env;
      if (style.background === "box" || style.background === "glass") {
        ctx.fillStyle = style.background === "box" ? "rgba(0,0,0,0.62)" : "rgba(20,20,24,0.45)";
        const pad = size * 0.3;
        ctx.beginPath();
        ctx.roundRect(x - pad, y - size - pad * 0.4 + dy, lineW + pad * 2, lh + pad * 0.2, size * 0.3);
        ctx.fill();
      }
      ctx.save();
      ctx.translate(w / 2, y + dy);
      ctx.scale(scale, scale);
      ctx.translate(-w / 2, -y);
      for (const i of line) {
        const word = words[i]?.text ?? "";
        const wordMode = style.karaoke || style.reveal;
        const isCur = wordMode && i === cur;
        if (style.reveal && i > cur) {
          // Not yet spoken: reserve the space so the line does not jump.
          x += ctx.measureText(`${word} `).width;
          continue;
        }
        const wt = words[i];
        // Reveal fade-in over the first 120 ms of the word.
        const born = style.reveal && wt ? Math.min(1, Math.max(0, (t - wt.start) / 0.12)) : 1;
        ctx.globalAlpha = env * born;
        if (style.background === "shadow" || style.background === "none") {
          ctx.lineWidth = Math.max(2, size * 0.14);
          ctx.strokeStyle = "rgba(0,0,0,0.85)";
          ctx.lineJoin = "round";
          ctx.strokeText(word, x, y);
        }
        ctx.fillStyle = isCur ? style.highlight : style.color;
        if (isCur) {
          ctx.shadowColor = style.highlight;
          ctx.shadowBlur = size * 0.4;
        }
        ctx.fillText(word, x, y);
        ctx.shadowBlur = 0;
        x += ctx.measureText(`${word} `).width;
      }
      ctx.restore();
      y += lh;
    }
  }
  ctx.restore();
}

/** A selectable subtitle file of an episode. */
export interface SubtitleSource {
  /** Player id as string (stable per episode). */
  id: string;
  label: string;
  src: string;
  format: string;
  playerId: number;
}

/**
 * Collects subtitle files from all players of an episode: one per player, ASS preferred (same
 * timings as VTT, but may carry karaoke tags), duplicates by URL removed.
 * @param players Players with their `subtitles` arrays.
 * @param labelOf Player display name.
 */
export function subtitleSourcesOf<P extends { id: number; subtitles?: ReadonlyArray<{ format: string; src: string }> | null }>(players: readonly P[], labelOf: (p: P) => string): SubtitleSource[] {
  const out: SubtitleSource[] = [];
  const seen = new Set<string>();
  for (const p of players) {
    const list = p.subtitles ?? [];
    const best = list.find((s) => s.format.toLowerCase() === "ass") ?? list.find((s) => s.format.toLowerCase() === "vtt") ?? list[0];
    if (!best?.src || seen.has(best.src)) continue;
    seen.add(best.src);
    out.push({ id: String(p.id), label: `${labelOf(p)} · ${best.format.toUpperCase()}`, src: best.src, format: best.format.toLowerCase(), playerId: p.id });
  }
  return out;
}
