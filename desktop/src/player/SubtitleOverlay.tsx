/**
 * Subtitle overlay for the player: frame-accurate timing (reads `video.currentTime` every animation
 * frame, not the 4 Hz `timeupdate`), user style, appear animations and karaoke highlight of the
 * current word. Positioned inside the visible picture (letterbox-aware).
 * @module player/SubtitleOverlay
 */
import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { containBox } from "../lib/ocrLayout";
import { activeCues, cueWords, currentWordIndex, type Cue, type SubtitleStyle } from "../lib/subtitles";

/**
 * CSS class of a word for the karaoke / YouTube reveal modes.
 * @param i Word index in the cue.
 * @param cur Index of the word being spoken (−1 before the first).
 * @param style Subtitle style.
 * @returns `w` plus `cur` (spoken now), `done` (already spoken) or `todo` (hidden in reveal mode).
 */
export function wordClass(i: number, cur: number, style: Pick<SubtitleStyle, "karaoke" | "reveal">): string {
  if (!style.karaoke && !style.reveal) return "w";
  if (i === cur) return "w cur";
  if (i < cur) return "w done";
  return style.reveal ? "w todo" : "w";
}

/** Props. */
export interface SubtitleOverlayProps {
  video: HTMLVideoElement | null;
  cues: readonly Cue[];
  style: SubtitleStyle;
}

/**
 * Overlay component.
 * @param props Component props.
 */
export function SubtitleOverlay({ video, cues, style }: SubtitleOverlayProps): ReactNode {
  const [t, setT] = useState(0);
  const [box, setBox] = useState({ left: 0, top: 0, width: 0, height: 0 });
  const raf = useRef(0);

  useEffect(() => {
    if (!video || !cues.length) return;
    let last = -1;
    /** Polls the playback position each frame (cheap; state only changes on new 1/30 s). */
    const loop = (): void => {
      raf.current = requestAnimationFrame(loop);
      const now = video.currentTime - style.offset;
      if (Math.abs(now - last) >= 1 / 30) {
        last = now;
        setT(now);
      }
    };
    loop();
    const measure = (): void => setBox(containBox(video.clientWidth, video.clientHeight, video.videoWidth, video.videoHeight));
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(video);
    video.addEventListener("loadedmetadata", measure);
    return () => {
      cancelAnimationFrame(raf.current);
      ro.disconnect();
      video.removeEventListener("loadedmetadata", measure);
    };
  }, [video, cues, style.offset]);

  // `enabled` only drives the automatic choice of a source; an explicitly chosen source always shows.
  if (!cues.length || !box.height) return null;
  const active = activeCues(cues, t);
  const fontSize = Math.max(12, box.height * style.size * 0.62);
  const vars = {
    "--sub-size": `${fontSize}px`,
    "--sub-color": style.color,
    "--sub-hl": style.highlight,
    "--sub-weight": style.weight,
    left: box.left,
    width: box.width,
    [style.position === "top" ? "top" : "bottom"]: (style.position === "top" ? box.top : box.top) + box.height * style.margin,
  } as CSSProperties;
  return (
    <div className={`subs subs-${style.background} subs-anim-${style.animation}`} style={vars} aria-live="polite">
      {active.map((cue) => {
        const words = cueWords(cue);
        const cur = currentWordIndex(words, t);
        let wi = 0;
        return (
          <div key={`${cue.start}-${cue.text}`} className="sub-cue">
            {cue.text.split("\n").map((line, li) => (
              <div key={li} className="sub-line">
                {line
                  .split(/\s+/)
                  .filter(Boolean)
                  .map((w) => {
                    const i = wi++;
                    const cls = wordClass(i, cur, style);
                    return (
                      <span key={i} className={cls}>
                        {w}{" "}
                      </span>
                    );
                  })}
              </div>
            ))}
          </div>
        );
      })}
    </div>
  );
}
